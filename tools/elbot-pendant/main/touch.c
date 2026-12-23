#include "touch.h"

#define CAPACITY 4
#define MAX_TAP_AGE 160
#define MAX_SAMPLE_GAP 20

static bool inside(const TouchState *t) {
    return t->live.x >= t->left && t->live.x <= t->right &&
           t->live.y >= t->top && t->live.y <= t->bottom;
}

void touch_reset_view(TouchState *t) {
    t->count = t->displayed = 0;
    t->eligible = t->holding = false;
}

// One producer owns the CST816D. Queue only the first point of each contact so a
// whole tap during a display flush survives, without a backlog of motion samples.
void touch_feed(TouchState *t, const uint8_t *r, bool boot, uint32_t now) {
    if (!boot || !r || now - t->seen >= MAX_SAMPLE_GAP) {
        t->holding = t->eligible = false;
    }
    if (!r) {
        // A short bus glitch must not type the same key twice. Holds already ended.
        if (now - t->seen >= MAX_SAMPLE_GAP) t->live.id = 0;
        return;
    }
    t->seen = now;
    int x = ((r[1] & 15) << 8) | r[2];
    int y = ((r[3] & 15) << 8) | r[4];
    unsigned event = r[1] >> 6;
    if (r[0] != 1 || x >= 240 || y >= 284 || event == 1 || event == 3) {
        t->holding = t->eligible = false;
        t->live.id = 0;
        return;
    }
    if (!t->live.id) {
        if (!++t->next_id) ++t->next_id;
        t->live = (TouchPoint){x, y, t->next_id, now};
        t->initial_x = x;
        t->initial_y = y;
        t->eligible = boot;
        if (t->count < CAPACITY) {
            t->queue[(t->first + t->count++) % CAPACITY] = t->live;
        }
    } else {
        t->live.x = x;
        t->live.y = y;
        if (t->holding && !inside(t)) t->holding = false;
    }
}

TouchPoint touch_next(TouchState *t, uint32_t now, bool *more) {
    *more = false;
    if (t->displayed) {
        if (t->displayed == t->live.id && now - t->seen < MAX_SAMPLE_GAP) return t->live;
        t->displayed = 0;
        *more = t->count != 0;
        return (TouchPoint){0};
    }
    while (t->count) {
        TouchPoint p = t->queue[t->first];
        t->first = (t->first + 1) % CAPACITY;
        --t->count;
        if (now - p.started > MAX_TAP_AGE) continue;
        t->displayed = p.id;
        *more = t->live.id != p.id;
        return p;
    }
    return (TouchPoint){0};
}

// Buffered taps are for the UI only. A command requires the original live
// contact with BOOT still held and a fresh sample inside the actual button.
bool touch_begin_hold(TouchState *t, int left, int top, int right, int bottom, uint32_t now) {
    if (!t->displayed || t->displayed != t->live.id) return false;
    t->left = left;
    t->right = right;
    t->top = top;
    t->bottom = bottom;
    t->holding = t->eligible && now - t->seen < MAX_SAMPLE_GAP && inside(t) &&
                 t->initial_x >= left && t->initial_x <= right &&
                 t->initial_y >= top && t->initial_y <= bottom;
    t->eligible = false;
    return t->holding;
}

bool touch_holding(const TouchState *t, uint32_t now) {
    return t->holding && now - t->seen < MAX_SAMPLE_GAP;
}
