// The Rust harness forwards requests to a paired Remote on loopback only.
#include "control.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int64_t time_ms = 1, release_ms = 480;
static bool lift_finger;
static int attempts, pulses, ends, writes;
static bool release_on_start, drop_pulse, no_reply;
static int64_t clock_ms(void) { return time_ms; }
static Contact contact(void) {
    bool down = time_ms < release_ms && !(release_on_start && time_ms >= 50);
    return (Contact){time_ms, lift_finger && !down ? 0 : 7, lift_finger || down};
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
    if (!strcmp(name, "jog_start") && release_on_start) time_ms = 50;
    if ((!strcmp(name, "jog_pulse") && drop_pulse) || (!strcmp(name, "jog_start") && no_reply)) return NULL;
    return cJSON_Parse(line);
}

static Intent prepare(Action a) {
    usleep(180000);
    time_ms = 1;
    Arm arm = inspect(call);
    fprintf(stderr, "Simulated state=%d, mode=%d, X=%.2f\n", arm.condition, arm.mode, arm.pose[0]);
    assert(arm.simulated && arm.condition == READY);
    return (Intent){ .action=a, .shown=arm, .axis=0, .speed=5, .direction=1, .gesture=7, .pressed=1 };
}

static Outcome run(Intent i) { return perform(&i, call, clock_ms, contact, wait_ms); }

int main(void) {
    Intent j = prepare(JOG);
    assert(!held(&j, (Contact){1,7,false}, 1));
    assert(!held(&j, (Contact){1,6,true}, 1));
    assert(!held(&j, (Contact){1,7,true}, CONTACT_MS+2));
    assert(held(&j, (Contact){2001,7,true}, 2001));
    assert(held(&j, (Contact){30000,7,true}, 30000));
    assert(!held(&j, (Contact){30001,7,true}, 30001));
    assert(!held(&j, (Contact){8020,7,false}, 8020));
    assert(!held(&j, (Contact){8020,0,true}, 8020));
    assert(!held(&j, (Contact){8020,7,true}, 8120));
    j.shown.id[0] = '!';
    assert(run(j) == REFUSED && attempts == 0);
    j = prepare(JOG);
    // Hold past two seconds on the simulated Remote, then release BOOT.
    release_ms = 3480;
    assert(run(j) == SENT && attempts == 1 && pulses == 34 && ends == 1);
    release_ms = 480;
    Intent point = prepare(TEACH);
    assert(point.shown.pose[0] > j.shown.pose[0] + 10);
    assert(!held(&point, (Contact){2001,7,true}, 2001));
    point.point = 1;
    assert(run(point) == SENT);
    Intent io = prepare(DIGITAL);
    io.on = true;
    assert(run(io) == SENT && writes == 2);
    io = prepare(DIGITAL);
    assert(io.shown.d1 == 1);
    assert(run(io) == SENT);
    j = prepare(JOG);
    j.axis = 6;
    release_on_start = true;
    assert(run(j) == SENT && attempts == 2 && pulses == 34 && ends == 2);
    release_on_start = false;
    j = prepare(JOG);
    drop_pulse = true;
    assert(run(j) == UNCERTAIN && attempts == 3 && pulses == 35 && ends == 3);
    drop_pulse = false;
    j = prepare(JOG);
    no_reply = true;
    assert(run(j) == UNCERTAIN && attempts == 4 && pulses == 35 && ends == 3);
    no_reply = false;
    // After the lost response has expired, a new explicit hold ends on touch-up alone.
    usleep(1200000);
    j = prepare(JOG);
    j.direction = -1;
    release_ms = 2680;
    lift_finger = true;
    assert(run(j) == SENT && attempts == 5 && pulses == 61 && ends == 4);
    usleep(180000);
    assert(inspect(call).condition == READY);
    return 0;
}
