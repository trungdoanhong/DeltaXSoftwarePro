#pragma once
#include "control.h"
typedef enum { SET_WIFI, PAIR, UNLOCK, LOCK, DRIVES, MODE, OPERATE, FORGET } Request;
typedef enum { WIFI_SETUP, CONNECTING, UNPAIRED, SYNC, PAIRED } Connection;
typedef struct {
    Request kind;
    Intent intent;
    char ssid[33], secret[96];
} Job;
typedef struct {
    Connection connection;
    Arm arm;
    bool engineer;
    int64_t updated;
    unsigned completed;
    Outcome result;
    Request last;
    int64_t completed_at;
} Status;

void network_init(void);
bool submit(Job *job);
Status latest(void);
Contact current_contact(void);
