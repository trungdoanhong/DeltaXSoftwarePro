// The Rust harness forwards requests to a paired Remote on loopback only.
#include "control.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int64_t time_ms = 1, release_ms = 480;
static bool confirm;
static JogReason reason;
static int attempts, pulses, ends, writes;
static int samples;
static JogSample live;
static bool release_on_start, released, drop_pulse, drop_stop, no_reply, slow_inspection;
static int64_t clock_ms(void) { return time_ms; }
static Contact contact(void) {
    bool down = time_ms < release_ms && !released;
    return (Contact){time_ms, down ? 7 : 0, confirm, down ? JOG_NONE : JOG_RELEASE};
}
static void wait_ms(int ms) { usleep(ms * 1000); time_ms += ms; }

static cJSON *call(const char *name, cJSON *args) {
    if (!strcmp(name, "jog_start")) attempts++;
    if (!strcmp(name, "jog_stop")) ends++;
    if (!strcmp(name, "jog_pulse")) pulses++;
    if (!strcmp(name, "set_var") || !strcmp(name, "device_action")) writes++;
    char *text = cJSON_PrintUnformatted(args);
    printf("{\"name\":\"%s\",\"args\":%s}\n", name, text);
    fflush(stdout);
    cJSON_free(text);
    cJSON_Delete(args);
    char line[65536];
    assert(fgets(line, sizeof line, stdin));
    if (!strcmp(name, "jog_start") && release_on_start) released = true;
    if (!strcmp(name, "list_devices") && slow_inspection) time_ms += 205;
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
    confirm = i.action != JOG;
    return perform(&i, call, clock_ms, contact, wait_ms, &reason);
}

int main(void) {
    assert(jog_timeout("jog_start") == 170 && jog_timeout("jog_pulse") == 170);
    assert(jog_timeout("jog_stop") > 500);
    cJSON *old = cJSON_Parse("{\"ageMs\":550,\"position\":{\"x\":1,\"y\":2,\"z\":3,\"w\":4,\"u\":5,\"v\":6}}");
    assert(!jog_sample(old,7,900,&live));
    cJSON_Delete(old);
    Intent j = prepare(JOG);
    assert(held(&j, (Contact){1,7,false}, 1));
    assert(!held(&j, (Contact){1,6,true}, 1));
    assert(!held(&j, (Contact){1,7,true}, CONTACT_MS+2));
    assert(held(&j, (Contact){2001,7,true}, 2001));
    assert(held(&j, (Contact){30000,7,true}, 30000));
    assert(!held(&j, (Contact){30001,7,true}, 30001));
    assert(held(&j, (Contact){8020,7,false}, 8020));
    assert(!held(&j, (Contact){8020,0,true}, 8020));
    assert(!held(&j, (Contact){8020,7,true}, 8120));
    assert(!held(&j,(Contact){8020,7,false,JOG_TOUCH_IO},8020));
    release_ms = 35;
    assert(run(j) == CANCELLED && attempts == 0 && reason == JOG_TAP);
    release_ms = 480;
    j = prepare(JOG);
    j.shown.id[0] = '!';
    assert(run(j) == REFUSED && attempts == 0);
    j = prepare(JOG);
    // Hold Z- with no BOOT, then lift the finger.
    j.axis = 2;
    j.direction = -1;
    j.speed = 1;
    release_ms = 3480;
    assert(run(j) == SENT && attempts == 1 && pulses == 34 && ends == 1);
    release_ms = 480;
    Intent point = prepare(TEACH);
    assert(reason == JOG_RELEASE);
    assert(point.shown.pose[2] < j.shown.pose[2] - 2);
    assert(samples > 5 && live.pose[2] < j.shown.pose[2] - 1);
    assert(!held(&point,(Contact){1,7,false},1));
    assert(!held(&point, (Contact){2001,7,true}, 2001));
    point.point = 1;
    assert(run(point) == SENT);
    Intent io = prepare(DIGITAL);
    assert(!held(&io,(Contact){1,7,false},1));
    io.on = true;
    assert(run(io) == SENT && writes == 2);
    io = prepare(DIGITAL);
    assert(io.shown.d1 == 1);
    assert(run(io) == SENT);
    j = prepare(JOG);
    j.axis = 6;
    release_on_start = true;
    assert(run(j) == SENT && attempts == 2 && pulses == 34 && ends == 2);
    release_on_start = released = false;
    j = prepare(JOG);
    drop_pulse = true;
    assert(run(j) == UNCERTAIN && attempts == 3 && pulses == 35 && ends == 3);
    assert(reason == JOG_PULSE_LOST);
    drop_pulse = false;
    j = prepare(JOG);
    no_reply = true;
    assert(run(j) == UNCERTAIN && attempts == 4 && pulses == 35 && ends == 3);
    assert(reason == JOG_START_UNKNOWN);
    no_reply = false;
    // After the lost response has expired, a new explicit hold ends on touch-up alone.
    usleep(1200000);
    j = prepare(JOG);
    j.direction = -1;
    // Even a 205 ms preflight does not count as a delayed heartbeat.
    release_ms = 2680;
    slow_inspection = true;
    assert(run(j) == SENT && attempts == 5 && pulses == 59 && ends == 4 && reason == JOG_RELEASE);
    slow_inspection = false;
    // A lift is not proof that the stop arrived. Never replay a lost acknowledgement.
    j = prepare(JOG);
    release_ms = 200;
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
    assert(inspect(call).condition == READY);
    return 0;
}
