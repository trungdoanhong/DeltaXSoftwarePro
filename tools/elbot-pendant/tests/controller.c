// The Rust harness forwards requests to a paired Remote on loopback only.
#include "control.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int64_t time_ms = 1;
static int attempts, pulses, ends, writes;
static bool release_on_start, drop_pulse, no_reply;
static int64_t clock_ms(void) { return time_ms; }
static Contact contact(void) { return (Contact){time_ms, 7, time_ms < 480 && !(release_on_start && attempts == 2)}; }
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
    assert(!held(&j, (Contact){2001,7,true}, 2001));
    j.shown.id[0] = '!';
    assert(run(j) == REFUSED && attempts == 0);
    j = prepare(JOG);
    assert(run(j) == SENT && attempts == 1 && pulses == 4 && ends == 1);
    Intent point = prepare(TEACH);
    assert(point.shown.pose[0] > j.shown.pose[0]);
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
    assert(run(j) == SENT && attempts == 2 && pulses == 4 && ends == 2);
    release_on_start = false;
    j = prepare(JOG);
    drop_pulse = true;
    assert(run(j) == UNCERTAIN && attempts == 3 && pulses == 5 && ends == 3);
    j = prepare(JOG);
    no_reply = true;
    assert(run(j) == UNCERTAIN && attempts == 4 && pulses == 5 && ends == 3);
    usleep(1200000);
    assert(inspect(call).condition == READY);
    return 0;
}
