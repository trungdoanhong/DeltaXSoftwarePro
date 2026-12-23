#include "touch.h"

#define DEFAULT_CAPACITY 4
#define CAPACITY (sizeof t->queue / sizeof t->queue[0])
#define LOGIN_KEY_AGE 1000
#define MAX_TAP_AGE 160
#define MAX_SAMPLE_GAP 20
#define REARM_MS 35

// One immediate retry for an I2C transport failure only. A valid up event,
// invalid point or slide must always be processed, never filtered away.
bool touch_read(TouchRead read, uint8_t *report) {
    return read(report) || read(report);
}

static void cancel_hold(TouchState *t, JogReason why) {
    if (t->holding) t->end = why;
    t->holding = t->eligible = false;
}

JogReason touch_end(const TouchState *t, uint32_t now) {
    if (t->end == JOG_TAP_WAIT) {
        uint32_t age=now-t->up_since;
        if (t->live.id || !t->up_seen || now-t->seen >= MAX_SAMPLE_GAP ||
            age > (t->mode==TOUCH_JOG ? 160 : 2100))
            return JOG_CANCEL;
        if (age<REARM_MS) return JOG_TAP_WAIT;
        if (t->mode==TOUCH_RELEASE) return RELEASE_CONFIRMED;
        if (t->mode==TOUCH_REVIEW) return TOUCH_CONFIRMED;
        return JOG_STEP;
    }
    if (!t->holding) return t->end ? t->end : JOG_CANCEL;
    return now - t->seen < MAX_SAMPLE_GAP ? JOG_NONE : JOG_SAMPLE_GAP;
}

static bool inside(const TouchState *t) {
    return t->live.x >= t->left && t->live.x <= t->right &&
           t->live.y >= t->top && t->live.y <= t->bottom;
}

void touch_reset_view(TouchState *t) {
    t->end = JOG_CANCEL;
    t->login = false;
    t->count = t->displayed = 0;
    cancel_hold(t,JOG_CANCEL);
}

// One producer owns the CST816D. Queue only the first point of each contact so a
// whole tap during a display flush survives, without a backlog of motion samples.
void touch_feed(TouchState *t, const uint8_t *r, uint32_t now) {
    if (!r || now - t->seen >= MAX_SAMPLE_GAP) {
        if (t->end == JOG_TAP_WAIT) t->end = JOG_CANCEL;
        if (t->live.id && !t->interrupted) ++t->drops;
        t->interrupted = true;
        if (t->live.id) t->wait_up = true;
        cancel_hold(t,r ? JOG_SAMPLE_GAP : JOG_TOUCH_IO);
        t->up_seen = false;
        if (!r) {
            if (now - t->seen >= MAX_SAMPLE_GAP) t->live.id = 0;
            return;
        }
    }
    t->interrupted = false;
    t->seen = now;
    int x = ((r[1] & 15) << 8) | r[2];
    int y = ((r[3] & 15) << 8) | r[4];
    unsigned event = r[1] >> 6;
    if (r[0] == 0 || (r[0] == 1 && event == 1)) {
        uint32_t duration = now - t->live.started;
        bool inside_at_lift=!r[0] || (x>=t->left && x<=t->right && y>=t->top && y<=t->bottom);
        bool tap=inside_at_lift && duration>=45 && duration<JOG_PRESS_MS;
        if (t->mode!=TOUCH_JOG) {
            // Only the original uninterrupted contact can confirm. A release
            // command needs a deliberate hold as well as the support review.
            unsigned minimum=t->mode==TOUCH_RELEASE ? RELEASE_HOLD_MS : 35;
            tap=inside_at_lift && duration>=minimum && duration<5000;
        }
        cancel_hold(t,tap ? JOG_TAP_WAIT : JOG_RELEASE);
        t->live.id = 0;
        if (!t->up_seen) t->up_since = now;
        t->up_seen = true;
        if (now - t->up_since >= REARM_MS) t->wait_up = false;
        return;
    }
    t->up_seen = false;
    if (t->end == JOG_TAP_WAIT) t->end = JOG_CANCEL;
    if (r[0] != 1 || x >= 240 || y >= 284 || event == 3) {
        if (t->live.id) ++t->drops;
        cancel_hold(t,JOG_BAD_TOUCH);
        t->wait_up = true;
        t->live.id = 0;
        return;
    }
    if (!t->live.id) {
        if (!++t->next_id) ++t->next_id;
        t->live = (TouchPoint){x, y, t->next_id, now};
        t->initial_x = x;
        t->initial_y = y;
        t->eligible = !t->wait_up;
        if (t->count < (t->login ? CAPACITY : DEFAULT_CAPACITY)) {
            t->queue[(t->first + t->count++) % CAPACITY] = t->live;
        }
    } else {
        t->live.x = x;
        t->live.y = y;
        if (t->holding && !inside(t)) cancel_hold(t,JOG_SLIDE);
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
        // Only text keys can wait for the login screen to finish painting.
        // Exclude the bottom row of actions, especially Sign in.
        bool key=t->login && ((p.y>=66 && p.y<238) ||
                             (p.y>=25 && p.y<65 && p.x>=175));
        if (now - p.started > (key ? LOGIN_KEY_AGE : MAX_TAP_AGE)) continue;
        t->displayed = p.id;
        *more = t->live.id != p.id;
        return p;
    }
    return (TouchPoint){0};
}

// Buffered taps are for the UI only. A command requires the original live
// contact and fresh coordinates. Only a clean release can confirm a reviewed action.
bool touch_begin_hold(TouchState *t, int left, int top, int right, int bottom, TouchMode mode, uint32_t now) {
    if (!t->displayed || t->displayed != t->live.id) return false;
    t->left = left;
    t->right = right;
    t->top = top;
    t->bottom = bottom;
    t->mode = mode;
    t->holding = t->eligible && now - t->seen < MAX_SAMPLE_GAP && inside(t) &&
                 t->initial_x >= left && t->initial_x <= right &&
                 t->initial_y >= top && t->initial_y <= bottom;
    t->eligible = false;
    t->end = t->holding ? JOG_NONE : JOG_REARM;
    t->wait_up = true;
    return t->holding;
}

bool touch_holding(const TouchState *t, uint32_t now) {
    return touch_end(t,now) == JOG_NONE;
}
