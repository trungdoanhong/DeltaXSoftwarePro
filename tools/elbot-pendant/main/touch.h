#pragma once
#include <stdint.h>
#include <stdbool.h>

typedef struct {
    int x, y;
    uint32_t id, started;
} TouchPoint;

typedef struct {
    TouchPoint queue[4], live;
    unsigned first, count;
    uint32_t next_id, displayed, seen;
    bool eligible, holding;
    int left, top, right, bottom;
    int initial_x, initial_y;
} TouchState;

void touch_feed(TouchState *t, const uint8_t *report, bool boot, uint32_t now);
TouchPoint touch_next(TouchState *t, uint32_t now, bool *more);
void touch_reset_view(TouchState *t);
bool touch_begin_hold(TouchState *t, int left, int top, int right, int bottom, uint32_t now);
bool touch_holding(const TouchState *t, uint32_t now);
