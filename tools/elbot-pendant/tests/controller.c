// The Rust harness forwards requests to a paired Remote on loopback only.
#include "control.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int64_t time_ms = 1, release_ms = 480;
static JogReason confirmation;
static bool tap, interrupt_review;
static JogReason reason;
static int attempts, pulses, ends, writes;
static int samples;
static JogSample live;
static bool release_on_start, released, drop_pulse, drop_stop, no_reply, slow_inspection;
static int64_t clock_ms(void) { return time_ms; }
static Contact contact(void) {
    if (confirmation) return (Contact){time_ms,7,confirmation};
    bool down = time_ms < release_ms && !released;
    return (Contact){time_ms, down ? 7 : 0, down ? JOG_NONE : tap ? (time_ms < release_ms+35 ? JOG_TAP_WAIT : JOG_STEP) : JOG_RELEASE};
}
static void wait_ms(int ms) { usleep(ms * 1000); time_ms += ms; }

static cJSON *call(const char *name, cJSON *args) {
    if (!strcmp(name, "jog_start")) attempts++;
    if (!strcmp(name, "jog_stop")) ends++;
    if (!strcmp(name, "jog_pulse")) pulses++;
    if (!strcmp(name, "set_var") || !strcmp(name,PENDANT_TEACH) || !strcmp(name, "device_action") || !strcmp(name,PENDANT_OUTPUT)) writes++;
    char *text = cJSON_PrintUnformatted(args);
    printf("{\"name\":\"%s\",\"args\":%s}\n", name, text);
    fflush(stdout);
    cJSON_free(text);
    cJSON_Delete(args);
    char line[65536];
    assert(fgets(line, sizeof line, stdin));
    if (!strcmp(name, "jog_start") && release_on_start) released = true;
    if (!strcmp(name, "list_devices") && slow_inspection) time_ms += 205;
    if (!strcmp(name, "list_devices") && interrupt_review) confirmation=JOG_CANCEL;
    if (!strcmp(name, "jog_stop") && drop_stop) return NULL;
    if ((!strcmp(name, "jog_pulse") && drop_pulse) || (!strcmp(name, "jog_start") && no_reply)) return NULL;
    cJSON *reply = cJSON_Parse(line);
    if (!strcmp(name, "jog_pulse") && jog_sample(reply,7,time_ms,&live)) {
        assert(live.gesture == 7 && live.joints_known && time_ms - live.sampled < SAMPLE_MS);
        ++samples;
    }
    return reply;
}

static Intent prepare(Action a) {
    usleep(180000);
    time_ms = 1;
    Arm arm = inspect(call);
    fprintf(stderr, "Simulated state=%d, mode=%d, X=%.2f\n", arm.condition, arm.mode, arm.pose[0]);
    assert(arm.simulated && arm.condition == READY);
    return (Intent){ .action=a, .shown=arm, .axis=0, .speed=5, .direction=1, .gesture=7, .pressed=1 };
}

static Outcome run(Intent i) {
    confirmation=i.action==JOG ? JOG_NONE : i.action==POWER_OFF ? RELEASE_CONFIRMED : TOUCH_CONFIRMED;
    return perform(&i, call, clock_ms, contact, wait_ms, &reason);
}

int main(void) {
    assert(jog_timeout("jog_start") == 170 && jog_timeout("jog_pulse") == 170);
    assert(jog_timeout("jog_stop") > 500);
    cJSON *old = cJSON_Parse("{\"ageMs\":550,\"position\":{\"x\":1,\"y\":2,\"z\":3,\"w\":4,\"u\":5,\"v\":6}}");
    assert(!jog_sample(old,7,900,&live));
    cJSON_Delete(old);
    Intent j = prepare(JOG);
    assert(held(&j, (Contact){1,7}, 1));
    assert(!held(&j, (Contact){1,6}, 1));
    assert(!held(&j, (Contact){1,7}, CONTACT_MS+2));
    assert(held(&j, (Contact){2001,7}, 2001));
    assert(held(&j, (Contact){30000,7}, 30000));
    assert(!held(&j, (Contact){30001,7}, 30001));
    assert(held(&j, (Contact){8020,7}, 8020));
    assert(!held(&j, (Contact){8020,0}, 8020));
    assert(!held(&j, (Contact){8020,7}, 8120));
    assert(!held(&j,(Contact){8020,7,JOG_TOUCH_IO},8020));
    release_ms = 35;
    assert(run(j) == CANCELLED && attempts == 0 && reason == JOG_TAP);
    release_ms=100;
    tap=true;
    j=prepare(JOG);
    j.axis=2; j.direction=-1; j.speed=20;
    assert(run(j)==SENT && reason==JOG_STEP_DONE && attempts==0);
    double z=j.shown.pose[2];
    tap=false;
    release_ms = 480;
    j = prepare(JOG);
    assert(fabs(j.shown.pose[2] - (z-1))<0.05);
    j.shown.id[0] = '!';
    assert(run(j) == REFUSED && attempts == 0);
    j = prepare(JOG);
    // Hold Z- with no BOOT, then lift the finger.
    j.axis = 2;
    j.direction = -1;
    j.speed = 1;
    release_ms = 3480;
    assert(run(j) == SENT && attempts == 1 && pulses == 32 && ends == 1);
    release_ms = 480;
    Intent point = prepare(TEACH);
    assert(reason == JOG_RELEASE);
    assert(point.shown.pose[2] < j.shown.pose[2] - 2);
    assert(samples > 5 && live.pose[2] < j.shown.pose[2] - 1);
    assert(!held(&point,(Contact){1,7},1));
    assert(held(&point,(Contact){1,7,TOUCH_CONFIRMED},130));
    assert(!held(&point,(Contact){1,7,TOUCH_CONFIRMED},2001));
    point.point = 1;
    point.direct_teach=true;
    point.shown.pose[0]+=1;
    assert(run(point)==REFUSED && !writes);
    point.shown.pose[0]-=1;
    interrupt_review=true;
    assert(run(point)==CANCELLED && !writes);
    interrupt_review=false;
    assert(run(point) == SENT);
    Intent io = prepare(DIGITAL);
    io.pin=1;
    assert(!held(&io,(Contact){1,7},1));
    io.on = true;
    // A direct tap is still tied to the displayed mode and the original
    // contact. An interrupted tap or a changed bank must never write.
    Intent wrong_bank=io;
    wrong_bank.shown.mode=2;
    assert(run(wrong_bank)==REFUSED && writes==1);
    interrupt_review=true;
    assert(run(io)==CANCELLED && writes==1);
    interrupt_review=false;
    assert(run(io) == SENT && writes == 2);
    assert(run(io)==REFUSED && writes==2);
    io = prepare(DIGITAL);
    io.pin=1;
    assert(io.shown.outputs[1] == 1);
    assert(run(io) == SENT);
    j = prepare(JOG);
    j.axis = 6;
    release_on_start = true;
    assert(run(j) == SENT && attempts == 2 && pulses == 32 && ends == 2);
    release_on_start = released = false;
    j = prepare(JOG);
    drop_pulse = true;
    assert(run(j) == UNCERTAIN && attempts == 3 && pulses == 33 && ends == 3);
    assert(reason == JOG_PULSE_LOST);
    drop_pulse = false;
    j = prepare(JOG);
    no_reply = true;
    assert(run(j) == UNCERTAIN && attempts == 4 && pulses == 33 && ends == 3);
    assert(reason == JOG_START_UNKNOWN);
    no_reply = false;
    // After the lost response has expired, a new explicit hold ends on touch-up alone.
    usleep(1200000);
    j = prepare(JOG);
    j.direction = -1;
    // Even a 205 ms preflight does not count as a delayed heartbeat.
    release_ms = 2680;
    slow_inspection = true;
    assert(run(j) == SENT && attempts == 5 && pulses == 57 && ends == 4 && reason == JOG_RELEASE);
    slow_inspection = false;
    // A lift is not proof that the stop arrived. Never replay a lost acknowledgement.
    j = prepare(JOG);
    release_ms = 400;
    drop_stop = true;
    assert(run(j) == UNCERTAIN && reason == JOG_STOP_UNKNOWN && attempts == 6 && ends == 5);
    drop_stop = false;
    j = prepare(JOG);
    j.speed = 20;
    j.axis = 3;
    assert(run(j) == REFUSED && attempts == 6);
    j.axis = 6;
    assert(run(j) == REFUSED && attempts == 6);
    j.axis = 2;
    j.direction = -1;
    release_ms = 860;
    samples = 0;
    assert(run(j) == SENT && reason == JOG_RELEASE && attempts == 7 && ends == 6);
    assert(samples >= 3 && live.pose[2] < j.shown.pose[2] - 5);
    fprintf(stderr,"20 mm/s, %d live samples: Z %.2f -> %.2f\n",samples,j.shown.pose[2],live.pose[2]);
    j = prepare(JOG);
    j.speed = 10;
    assert(run(j) == SENT && reason == JOG_RELEASE && attempts == 8 && ends == 7);
    usleep(180000);
    cJSON *mode_args=cJSON_CreateObject();
    cJSON_AddStringToObject(mode_args,"device",j.shown.id);
    cJSON *mode_report=call(PENDANT_READ_MODE,mode_args);
    assert(!strcmp(cJSON_GetObjectItem(mode_report,"text")->valuestring,"M12"));
    cJSON_Delete(mode_report);
    // Run all ten writes as the granted Operator. D1 was previously
    // written by the Engineer, so its previous value is already known.
    for (int pin=0;pin<10;pin++) {
        io=prepare(DIGITAL);
        io.direct_io=true; io.pin=pin; io.on=true;
        assert(io.shown.outputs[pin]!=-2 && run(io)==SENT);
        io=prepare(DIGITAL);
        io.direct_io=true; io.pin=pin;
        assert(io.shown.outputs[pin]==1 && run(io)==SENT);
    }
    cJSON *read=cJSON_CreateObject();
    cJSON_AddStringToObject(read,"device",io.shown.id);
    cJSON_AddStringToObject(cJSON_AddObjectToObject(read,"action"),"type","readInputs");
    cJSON *input_report=call("device_action",read);
    assert(cJSON_IsObject(input_report));
    cJSON_Delete(input_report);
    read=cJSON_CreateObject();
    cJSON *q=cJSON_AddObjectToObject(read,"query");
    cJSON_AddStringToObject(q,"device",io.shown.id);
    cJSON_AddNumberToObject(q,"limit",6);
    cJSON *lines=call("log_query",read);
    assert(cJSON_GetArraySize(cJSON_GetObjectItem(lines,"lines"))==6);
    cJSON_Delete(lines);
    tap=true; release_ms=115;
    j=prepare(JOG);
    j.axis=11;
    assert(j.shown.joints_known && run(j)==SENT);
    Intent back=prepare(JOG);
    assert(fabs(back.shown.joints[5]-j.shown.joints[5]-1)<0.05);
    back.axis=11; back.direction=-1;
    assert(run(back)==SENT);
    tap=false; release_ms=480;
    point=prepare(TEACH);
    point.point=2;
    point.direct_teach=true;
    assert(run(point)==SENT);
    Intent matrix=prepare(MAKE_GRID);
    matrix.grid=(Grid){.rows=2,.cols=3,.dx=10,.dy=-10,.lift=15,.pin=1,.feed=20};
    assert(grid_points(call,&matrix.grid));
    Grid bad=matrix.grid;
    char source[1152];
    bad.cols=11;
    assert(!grid_source(&bad,source,sizeof source));
    matrix.grid.points[0][2]++;
    assert(run(matrix)==REFUSED);
    matrix.grid.points[0][2]--;
    assert(run(matrix)==SENT);
    Intent job=prepare(RUN_JOB);
    unsigned count=0;
    bool running;
    do {
        assert(program_at(call,job.point,&job.program,&count,&running));
        if (!strcmp(job.program.name,"Pick Place 2x3")) break;
    } while (++job.point<count);
    assert(job.point<count);
    cJSON *args=cJSON_CreateObject();
    cJSON *req=cJSON_AddObjectToObject(args,"request");
    cJSON_AddStringToObject(req,"device",job.shown.id);
    cJSON_AddStringToObject(req,"program",job.program.id);
    cJSON_AddBoolToObject(req,"path",false);
    cJSON *report=call("dry_run",args);
    char *summary=cJSON_PrintUnformatted(report);
    fprintf(stderr,"Dry run: %.1200s\n",summary);
    cJSON_free(summary);
    assert(!strcmp(cJSON_GetObjectItem(report,"verdict")->valuestring,"completed"));
    assert(!cJSON_GetArraySize(cJSON_GetObjectItem(report,"collisions")));
    cJSON *robot=cJSON_GetObjectItem(cJSON_GetArrayItem(cJSON_GetObjectItem(report,"devices"),0),"robot");
    assert(cJSON_GetObjectItem(robot,"outputsOn")->valueint==6);
    assert(fabs(cJSON_GetObjectItem(cJSON_GetObjectItem(robot,"end"),"x")->valuedouble-matrix.grid.points[1][0]-20)<0.1);
    assert(fabs(cJSON_GetObjectItem(cJSON_GetObjectItem(robot,"end"),"y")->valuedouble-matrix.grid.points[1][1]+10)<0.1);
    cJSON_Delete(report);
    job.direct_run=true;
    cJSON *ok=call(PENDANT_DRY,program_args(&job.shown,&job.program));
    assert(cJSON_IsTrue(ok));
    cJSON_Delete(ok);
    job.program.revision++;
    assert(run(job)==REFUSED);
    job.program.revision--;
    assert(run(job)==SENT);
    usleep(200000);
    assert(program_at(call,job.point,&job.program,&count,&running) && running);
    args=cJSON_CreateObject();
    Arm busy=inspect(call);
    assert(busy.running && !strcmp(busy.running_id,job.program.id));
    cJSON_AddStringToObject(args,"project",job.shown.project);
    cJSON_AddStringToObject(args,"program",job.program.id);
    ok=call(PENDANT_FINISH,args);
    assert(cJSON_IsNull(ok));
    cJSON_Delete(ok);
    for(int k=0;k<30 && inspect(call).condition!=READY;k++) usleep(150000);
    Intent off=prepare(POWER_OFF);
    assert(!off.shown.running && off.shown.motors==1);
    assert(run(off)==REFUSED);
    off.supported=true;
    assert(!held(&off,(Contact){1,7,TOUCH_CONFIRMED},3));
    assert(!held(&off,(Contact){1,8,RELEASE_CONFIRMED},3));
    assert(run(off)==SENT);
    usleep(250000);
    Intent on=off;
    on.shown=inspect(call);
    on.action=POWER_ON;
    on.direct_hold=true;
    assert(on.shown.condition==RELEASED && run(on)==SENT);
    usleep(250000);
    Intent link={.action=ARM_DISCONNECT,.shown=inspect(call),.gesture=7,.pressed=1};
    assert(run(link)==SENT);
    assert(run(link)==REFUSED);
    link.shown=inspect(call);
    assert(link.shown.condition==NOT_CONNECTED && link.shown.can_connect);
    link.action=ARM_CONNECT;
    assert(run(link)==SENT);
    assert(run(link)==REFUSED);
    usleep(250000);
    on.shown=inspect(call);
    on.action=GO_HOME;
    assert(run(on)==SENT);
    return 0;
}
