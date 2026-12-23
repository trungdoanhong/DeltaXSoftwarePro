#pragma once
#include "control.h"
typedef enum { SET_WIFI, SCAN, PAIR, UNLOCK, LOCK, DRIVES, MODE, OPERATE, FORGET, PROGRAMS, LOGS, READ_POINTS, INPUTS, STOP_JOBS, DRY_CHECK } Request;
typedef enum { WIFI_SETUP, CONNECTING, UNPAIRED, SYNC, PAIRED, JOIN_FAILED } Connection;
#define AP_LIMIT 24
typedef struct {
    char ssid[33];
    int8_t rssi;
} AccessPoint;
typedef struct {
    unsigned count;
    AccessPoint items[AP_LIMIT];
} Networks;
void scan_results(Networks *result);

typedef struct {
    Request kind;
    Intent intent;
    char ssid[33], secret[96];
} Job;
typedef struct {
    Connection connection;
    Arm arm;
    JogSample sample;
    Program program;
    unsigned program_count;
    bool program_running;
    Grid grid;
    char log[6][66];
    bool engineer, pendant_jog, pendant_io, pendant_motors, pendant_teach, pendant_link, pendant_programs, initialized;
    int64_t updated;
    unsigned completed;
    Outcome result;
    JogReason jog_reason;
    Request last;
    int64_t completed_at;
} Status;

void network_init(void);
bool submit(Job *job);
Status latest(void);
Contact current_contact(void);
