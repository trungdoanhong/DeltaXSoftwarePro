#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "cJSON.h"
#include "jog.h"

typedef enum { LOST, NO_ARM, NOT_CONNECTED, DRIVE, BUSY, NEED_HOME, NEED_DRIVES, READY } Condition;
typedef struct {
    Condition condition;
    char id[65], fault[45], link[96], project[192];
    bool simulated, position, has_d1;
    bool joints_known;
    double pose[6], joints[6];
    int d1; // -1 = no acknowledged value
    int mode;
} Arm;

typedef enum { JOG, DIGITAL, TEACH } Action;
typedef struct {
    Action action;
    unsigned axis; // XYZ, WUV, J1..J6
    int direction;
    int speed;
    int point;
    bool on;
    Arm shown;
    int64_t pressed;
    uint32_t gesture;
} Intent;

typedef struct {
    int64_t seen;
    uint32_t gesture;
    bool boot;
    JogReason end;
} Contact;

// Display-only feedback, never used for arming or checking a pose.
typedef struct {
    uint32_t gesture;
    int64_t sampled;
    double pose[6], joints[6];
    bool joints_known;
} JogSample;

typedef enum { SENT, REFUSED, UNCERTAIN, CANCELLED } Outcome;

// Match the Remote safety rule for one hold. Never renew an expired lease.
#define JOG_MAX_MS 30000
#define CONFIRM_MS 2000
#define JOG_PRESS_MS 65
#define CONTACT_MS 85
#define START_MS 300
#define SAMPLE_MS 350
#define PULSE_TIMEOUT_MS 170
// Remote may wait up to 500 ms for the arm to settle after it receives stop.
#define STOP_TIMEOUT_MS 900
#define REFRESH_MS 650
#define STALE_MS 1500
// The transport consumes args. A successful JSON null is distinct from a failed call.
typedef cJSON *(*Call)(const char *name, cJSON *args);
typedef int64_t (*Clock)(void);
typedef Contact (*Sample)(void);
Arm inspect(Call call);
bool held(const Intent *intent, Contact contact, int64_t now);
bool jog_sample(const cJSON *reply, uint32_t gesture, int64_t sent, JogSample *out);
int jog_timeout(const char *name);
Outcome perform(const Intent *intent, Call call, Clock clock_ms, Sample sample, void (*wait_ms)(int),
                JogReason *reason);
