#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "cJSON.h"
#include "jog.h"

typedef enum { LOST, NO_ARM, NOT_CONNECTED, DRIVE, BUSY, NEED_HOME, NEED_DRIVES, READY, RELEASED } Condition;
typedef struct {
    Condition condition;
    char id[65], fault[45], link[96], project[192];
    bool simulated, position, running, can_connect;
    uint32_t baud;
    char running_id[97];
    bool joints_known;
    double pose[6], joints[6];
    int8_t outputs[10], inputs[12]; // -2 absent, -1 unknown, 0 off, 1 on
    int motors;
    int mode;
} Arm;

typedef enum { JOG, DIGITAL, TEACH, GO_HOME, POWER_ON, POWER_OFF, RUN_JOB, MAKE_GRID, ARM_CONNECT, ARM_DISCONNECT } Action;
typedef struct {
    char id[97], name[81];
    double revision;
} Program;
typedef struct {
    int rows, cols, dx, dy, lift, pin, feed;
    double points[2][6];
} Grid;
typedef struct {
    Action action;
    unsigned axis; // XYZ, WUV, J1..J6
    int direction;
    int speed;
    int point;
    int pin;
    Program program;
    Grid grid;
    bool on, supported, direct_io, direct_hold, direct_teach, direct_run;
    Arm shown;
    int64_t pressed;
    uint32_t gesture;
} Intent;

typedef struct {
    int64_t seen;
    uint32_t gesture;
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
#define PENDANT_RUN "pendant_run"
#define PENDANT_DRY "pendant_dry_run"
#define PENDANT_FINISH "pendant_finish"
#define PENDANT_TEACH "pendant_teach"
#define PENDANT_CONNECT "pendant_connect"
#define PENDANT_DISCONNECT "pendant_disconnect"
#define PENDANT_READ_MODE "pendant_read_mode"
#define PENDANT_OUTPUT "pendant_output"
#define PENDANT_STEP "pendant_step"
#define PENDANT_HOLD_MOTORS "pendant_hold_motors"
#define PENDANT_REVIEW_RELEASE "pendant_review_release"
#define PENDANT_RELEASE "pendant_release"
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
bool permitted(Action action, const Arm *arm);
bool same_arm(const Arm *a, const Arm *b);
bool grid_points(Call call, Grid *grid);
bool grid_source(const Grid *grid, char *out, size_t size);
cJSON *program_args(const Arm *arm, const Program *program);
bool program_at(Call call, unsigned index, Program *program, unsigned *count, bool *running);
bool held(const Intent *intent, Contact contact, int64_t now);
bool jog_sample(const cJSON *reply, uint32_t gesture, int64_t sent, JogSample *out);
int jog_timeout(const char *name);
Outcome perform(const Intent *intent, Call call, Clock clock_ms, Sample sample, void (*wait_ms)(int),
                JogReason *reason);
