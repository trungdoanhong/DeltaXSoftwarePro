#include "board.h"
#include "keypad.h"
#include "remote.h"
#include "labels.h"
#include <stdio.h>
#include <string.h>
#include <stdatomic.h>

#define T(k) words[vi][L_##k]
#define BG 0x0a1221
#define PANEL 0x1c304a
#define BLUE 0x135ed5
#define MINT 0x3fdec0
#define FG 0xf4f8ff
#define WARN 0xffba61
#define DANGER 0xa73928

typedef enum { DASH, SETTINGS, TOUCH_TEST, NETWORKS, SSID, PASSWORD, CODE, LOGIN, JOG_PAGE, IO, POINTS, MENU_PAGE, MACHINE, PROGRAM_PAGE, LOG_PAGE, GRID_PAGE, IN_PAGE } Page;
typedef enum { BACK, SETUP, LANGUAGE, LINK, AUTH, MOVE, BANK, STORE, GROUP, FEED,
               DIAG, READ, ON, OFF, SAVE_POINT, CLEAR, SUBMIT, RESCAN, MANUAL, MORE, INPUT, AP0, AP1, AP2, AP3, TEST_TOUCH, COUNT_TAP, MINUS=30, PLUS=40,
               MENU_KEY=50, ROBOT_KEY, PROGRAM_KEY, LOG_KEY, GRID_KEY, PREVIOUS, FOLLOWING, HOME_KEY,
               ENABLE_KEY, RELEASE_KEY, RUN_KEY, END_KEY, DRY_KEY, FIELD_KEY, SAVE_GRID, IN_KEY, READ_INPUTS, CONNECT_KEY, DISCONNECT_KEY } Key;
static Page page, rendered;
static Status s;
static bool first_status = true, vi = false, dirty = true, pending, finger;
static unsigned group, speed = 20, waiting, touch_id;
static int64_t last_draw;
static unsigned taps;
static int64_t jog_start, test_start, test_ms;
static unsigned test_drops;
static JogReason last_jog;
static int64_t reason_until;
static const char *jog_note(JogReason reason) {
    static const int labels[JOG_COUNT] = {
        [JOG_NONE]=L_hold, [JOG_RELEASE]=L_jogLift, [JOG_SLIDE]=L_jogSlide,
        [JOG_TOUCH_IO]=L_jogTouchIo, [JOG_SAMPLE_GAP]=L_jogGap, [JOG_BAD_TOUCH]=L_jogBadTouch,
        [JOG_REARM]=L_jogRearm, [JOG_LIMIT]=L_limit, [JOG_CANCEL]=L_jogCancel,
        [JOG_STALE]=L_jogStale, [JOG_CHANGED]=L_jogChanged, [JOG_NOT_READY]=L_jogNotReady,
        [JOG_START_LATE]=L_jogLate, [JOG_START_UNKNOWN]=L_jogUnknown,
        [JOG_PULSE_LATE]=L_jogPulseLate, [JOG_PULSE_LOST]=L_jogLost,
        [JOG_STOP_UNKNOWN]=L_jogStopUnknown, [JOG_NETWORK]=L_jogNetwork,
        [JOG_DENIED]=L_jogDenied, [JOG_REMOTE]=L_jogRemote, [JOG_WORKSPACE]=L_jogRange,
        [JOG_BUSY]=L_jogBusy, [JOG_TAP]=L_jogTap, [JOG_TAP_WAIT]=L_pending,
        [JOG_STEP]=L_pending, [JOG_STEP_DONE]=L_stepDone,
        [TOUCH_CONFIRMED]=L_pending, [RELEASE_CONFIRMED]=L_pending
    };
    return words[vi][labels[reason]];
}
static void jog_notice(JogReason reason) {
    last_jog = reason;
    reason_until = now_ms() + 8000;
}
static lv_obj_t *test_label;
static Arm drawn_arm;
static bool drawn_fresh;
static const char *drawn_message;
static char ssid[33];
static Networks nets;
static unsigned offset;
static Keypad pad;
static int64_t reveal_until, key_started;
static lv_obj_t *key_labels[12], *mode_label;
static lv_obj_t *entry, *line, *axis_value[3];
static Intent selected;
static unsigned action_key;
static int pin, point=1, slot, field;
static Grid grid={.rows=2,.cols=2,.dx=30,.dy=30,.lift=30,.pin=1,.feed=10};
static bool points_loaded;
static Program active;
static Arm active_arm;
static lv_area_t hit;
static atomic_uint gesture;
static atomic_uint last_sample;
static const char *axis_names[] = {"X","Y","Z","W","U","V","J1","J2","J3","J4","J5","J6"};
static const int conditions[] = {L_unknown,L_single,L_disconnected,L_drive,L_busy,L_home,L_drives,L_ready,L_released};

Contact current_contact(void) {
    unsigned g = atomic_load(&gesture);
    JogReason end = board_touch_end();
    if (end && end!=TOUCH_CONFIRMED && end!=RELEASE_CONFIRMED) g = 0;
    unsigned t = atomic_load(&last_sample);
    int64_t now = now_ms();
    return (Contact){now - (uint32_t)((uint32_t)now-t), g, end};
}

void touch_sample(bool down, int x, int y, uint32_t started) {
    if (page==LOGIN && down && !finger) {
        int64_t now=now_ms();
        key_started=now-(uint32_t)((uint32_t)now-started);
    }
    if (page == TOUCH_TEST && down && !finger) {
        test_start = now_ms();
        test_ms = 0;
    }
    if (page == TOUCH_TEST && finger && !down) test_ms = now_ms() - test_start;
    finger = down;
    if (page!=JOG_PAGE) return; // Direct actions are validated on lift.
    if (!atomic_load(&gesture)) return;
    if (!down || board_touch_end() ||
        x < hit.x1 || y < hit.y1 || x > hit.x2 || y > hit.y2) {
        atomic_store(&gesture, 0);
    } else {
        atomic_store(&last_sample, (uint32_t)now_ms());
    }
}

static void go(Page next) {
    atomic_store(&gesture, 0);
    explicit_bzero(&pad,sizeof pad);
    reveal_until = 0;
    if (next >= SSID && next <= LOGIN) {
        keypad_begin(&pad,next == SSID ? 32 : next == PASSWORD ? 63 : next == CODE ? 6 : 95, next == CODE);
    }
    page = next;
    dirty = true;
}

static bool fresh(void) {
    return s.connection == PAIRED && s.updated && now_ms() - s.updated < STALE_MS;
}
static bool enabled(void) { return fresh() && s.engineer && s.arm.condition == READY; }

static bool program_access(void) {
    return fresh() && (s.engineer || s.pendant_programs);
}

static bool program_ready(void) {
    return program_access() && s.arm.condition==READY && !s.arm.running;
}

static bool selected_running(void) {
    return s.arm.running && (*s.arm.running_id ? !strcmp(s.program.id,s.arm.running_id) : s.program_running);
}

static bool teach_enabled(void) {
    return fresh() && (s.engineer || s.pendant_teach) && s.arm.condition==READY;
}

static bool link_enabled(Action action) {
    return fresh() && s.pendant_link && permitted(action,&s.arm);
}

static bool io_enabled(void) {
    return fresh() && (s.engineer || s.pendant_io) && s.arm.condition==READY;
}

static bool motor_enabled(Action action) {
    return fresh() && (s.engineer || s.pendant_motors) &&
           (action!=POWER_OFF || s.pendant_jog) && permitted(action,&s.arm);
}

static bool jog_enabled(void) {
    return fresh() && (s.engineer || s.pendant_jog) && s.arm.condition == READY;
}

static void enqueue(Job job) {
    waiting = s.completed;
    pending = submit(&job);
    if (page != JOG_PAGE) dirty = true;
}

static bool direct_key(unsigned key) {
    switch (key) {
        case CONNECT_KEY: case DISCONNECT_KEY:
        case ON: case OFF: case SAVE_POINT: case HOME_KEY: case ENABLE_KEY:
        case RELEASE_KEY: case RUN_KEY: case SAVE_GRID: case CLEAR: return true;
        default: return false;
    }
}

// Capture what was actually on the display, then check it again on lift.
// perform() independently reads the project, device and pose before writing.
static bool action_available(unsigned key) {
    if (key==CLEAR) return page==SETTINGS;
    if (!fresh() || !drawn_fresh || !same_arm(&drawn_arm,&s.arm) ||
        s.arm.condition!=drawn_arm.condition) return false;
    if (key==CONNECT_KEY) return page==DASH && link_enabled(ARM_CONNECT);
    if (key==DISCONNECT_KEY) return page==MENU_PAGE && link_enabled(ARM_DISCONNECT);
    if (key==SAVE_POINT) return page==POINTS && teach_enabled() && selected.point==point;
    if (key==ENABLE_KEY || key==RELEASE_KEY)
        return page==MACHINE && motor_enabled(key==ENABLE_KEY ? POWER_ON : POWER_OFF);
    if (key!=HOME_KEY && key!=ON && key!=OFF && key!=RUN_KEY && !s.engineer) return false;
    switch (key) {
        case ON: case OFF:
            return page==IO && io_enabled() && pin==selected.pin &&
                   (pin>=8 || (s.arm.mode && s.arm.mode==drawn_arm.mode)) &&
                   s.arm.outputs[pin]==drawn_arm.outputs[pin] && s.arm.outputs[pin]!=-2 &&
                   s.arm.outputs[pin]!=(int)(key==ON);
        case HOME_KEY: return page==MACHINE && permitted(GO_HOME,&s.arm);
        case RUN_KEY:
            return page==PROGRAM_PAGE && program_ready() && *s.program.id && slot<s.program_count &&
                   (s.last!=DRY_CHECK || s.result==SENT) && !s.arm.running;
        case SAVE_GRID: return page==GRID_PAGE && points_loaded && enabled();
        default: return false;
    }
}

static void press(lv_event_t *event) {
    if (pending || dirty || page!=rendered || !finger || gesture) return;
    unsigned key=(uintptr_t)lv_event_get_user_data(event);
    TouchMode mode=TOUCH_REVIEW;
    if (page==JOG_PAGE && key>=MINUS && key<PLUS+3) {
        if (!jog_enabled()) return;
        selected=(Intent){.action=JOG,.axis=group*3+key%10,.direction=key>=PLUS?1:-1,
                          .speed=speed,.shown=s.arm};
        mode=TOUCH_JOG;
    } else {
        selected=(Intent){.shown=drawn_arm,.point=point,.pin=pin};
        if (!action_available(key)) return;
        switch (key) {
            case ON: case OFF: selected.action=DIGITAL; selected.on=key==ON; break;
            case CONNECT_KEY: selected.action=ARM_CONNECT; break;
            case DISCONNECT_KEY: selected.action=ARM_DISCONNECT; break;
            case SAVE_POINT: selected.action=TEACH; break;
            case HOME_KEY: selected.action=GO_HOME; break;
            case ENABLE_KEY: selected.action=POWER_ON; break;
            case RELEASE_KEY: selected.action=POWER_OFF; mode=TOUCH_RELEASE; break;
            case RUN_KEY: selected.action=RUN_JOB; selected.program=s.program; selected.point=slot; break;
            case SAVE_GRID: selected.action=MAKE_GRID; selected.grid=grid; break;
            case CLEAR: mode=TOUCH_RELEASE; break;
            default: return;
        }
    }
    lv_obj_get_coords(lv_event_get_target_obj(event), &hit);
    if (!board_begin_hold(&hit,mode)) {
        if (page==JOG_PAGE) jog_notice(JOG_REARM);
        else if (line) lv_label_set_text(line,T(touchAgain));
        return;
    }
    action_key=key;
    selected.pressed=now_ms();
    if (!++touch_id) ++touch_id;
    selected.gesture=touch_id;
    atomic_store(&last_sample,(uint32_t)selected.pressed);
    gesture=touch_id;
    if (page!=JOG_PAGE) return;
    jog_start=selected.pressed;
    last_jog=JOG_NONE;
    enqueue((Job){.kind=OPERATE,.intent=selected});
    if (!pending) {
        gesture=0;
        jog_notice(JOG_BUSY);
    }
}

static const char *form_title(void) {
    return page == SSID ? T(wifi) : page == PASSWORD ? ssid :
           page == CODE ? T(pairCode) : T(engineer);
}

static void start_scan(void) {
    offset = nets.count = 0;
    go(NETWORKS);
    enqueue((Job){.kind=SCAN});
}

static void send_form(void) {
    const char *text = pad.text;
    size_t len = strlen(text);
    Job job = {0};
    if (page == SSID && len && len <= 32) {
        strcpy(ssid, text);
        go(PASSWORD);
        return;
    } else if (page == PASSWORD && len >= 8 && len <= 63) {
        job.kind = SET_WIFI;
        strcpy(job.ssid, ssid);
    } else if (page == CODE && len == 6 && strspn(text, "0123456789") == 6) {
        job.kind = PAIR;
    } else if (page == LOGIN && len && len < sizeof job.secret) {
        job.kind = UNLOCK;
    } else {
        lv_label_set_text(line, page == PASSWORD ? T(short) : T(invalid));
        return;
    }
    strcpy(job.secret, text);
    enqueue(job);
    explicit_bzero(&job, sizeof job);
    go(DASH);
}

static void request_data(Request kind) {
    enqueue((Job){.kind=kind,.intent={.shown=s.arm,.point=slot,.program=s.program}});
}

static void adjust(int delta) {
    if (page==IO) pin=(pin+delta+10)%10;
    else if (page==POINTS) point=(point+delta+15)%16+1;
    else if (page==PROGRAM_PAGE && s.program_count) {
        slot=(slot+delta+(int)s.program_count)%(int)s.program_count;
        request_data(PROGRAMS);
    } else if (page==GRID_PAGE) {
        int *v[]={&grid.rows,&grid.cols,&grid.dx,&grid.dy,&grid.lift,&grid.pin,&grid.feed};
        const int low[]={1,1,-200,-200,5,0,1}, high[]={10,10,200,200,150,9,20};
        int n=*v[field]+delta;
        if ((field==2 || field==3) && !n) n+=delta;
        *v[field]=n<low[field]?high[field]:n>high[field]?low[field]:n;
    }
    dirty=true;
}

static void tap(lv_event_t *event) {
    if (pending || dirty || gesture || page != rendered) return;
    unsigned k = (uintptr_t)lv_event_get_user_data(event);
    switch (k) {
        case BACK: go(page == TOUCH_TEST ? SETTINGS : page == PASSWORD && nets.count ? NETWORKS : DASH); break;
        case RESCAN: start_scan(); break;
        case MANUAL: go(SSID); break;
        case MORE: offset = offset+4 < nets.count ? offset+4 : 0; dirty = true; break;
        case AP0: case AP1: case AP2: case AP3:
            if (page == NETWORKS && offset+k-AP0 < nets.count) {
                strcpy(ssid,nets.items[offset+k-AP0].ssid);
                go(PASSWORD);
            }
            break;
        case SETUP: go(SETTINGS); break;
        case TEST_TOUCH: test_drops = board_touch_drops(); taps = test_ms = 0; go(TOUCH_TEST); break;
        case COUNT_TAP: lv_label_set_text_fmt(line,T(taps),++taps); break;
        case LANGUAGE: vi = !vi; go(DASH); break;
        case LINK:
            if (s.connection == UNPAIRED) go(CODE);
            else if (s.connection == JOIN_FAILED && ssid[0]) go(PASSWORD);
            else start_scan();
            break;
        case AUTH:
            if (s.engineer) enqueue((Job){.kind=LOCK});
            else if (fresh()) go(LOGIN);
            break;
        case SUBMIT: send_form(); break;
        case MOVE: if (jog_enabled()) {group = 0; speed = 20; go(JOG_PAGE);} break;
        case GROUP:
            group = (group + 1) % 4;
            speed = group ? 5 : 20;
            go(JOG_PAGE);
            break;
        case FEED:
            if (speed == 1) speed = 2;
            else if (speed == 2) speed = 5;
            else if (!group && speed == 5) speed = 10;
            else if (!group && speed == 10) speed = 20;
            else speed = 1;
            go(JOG_PAGE);
            break;
        case BANK: if (fresh()) go(IO); break;
        case MENU_KEY: go(MENU_PAGE); break;
        case ROBOT_KEY: go(MACHINE); break;
        case PROGRAM_KEY: if (page!=PROGRAM_PAGE) slot=0; go(PROGRAM_PAGE); request_data(PROGRAMS); break;
        case LOG_KEY: go(LOG_PAGE); request_data(LOGS); break;
        case GRID_KEY: field=0; points_loaded=false; go(GRID_PAGE); request_data(READ_POINTS); break;
        case PREVIOUS: case FOLLOWING: adjust(k==PREVIOUS ? -1 : 1); break;
        case FIELD_KEY: field=(field+1)%7; dirty=true; break;
        case IN_KEY: go(IN_PAGE); break;
        case READ_INPUTS: request_data(INPUTS); break;
        case END_KEY: {
            if (!program_access() || !s.arm.running || !same_arm(&drawn_arm,&s.arm)) break;
            Program target=page==PROGRAM_PAGE ? s.program : active;
            if (page==DASH && *drawn_arm.running_id)
                strcpy(target.id,drawn_arm.running_id);
            if (*target.id && (!*s.arm.running_id || !strcmp(target.id,s.arm.running_id)))
                enqueue((Job){.kind=STOP_JOBS,.intent={.shown=s.arm,.program=target}});
            break;
        }
        case DRY_KEY: request_data(DRY_CHECK); break;
        case STORE: if (teach_enabled()) go(POINTS); break;
        case DIAG:
            if (fresh() && s.engineer && s.arm.condition == NEED_DRIVES)
                enqueue((Job){.kind=DRIVES, .intent.shown=s.arm});
            break;
        case READ: if (io_enabled()) enqueue((Job){.kind=MODE, .intent.shown=s.arm}); break;
    }
}

static lv_obj_t *label(int x, int y, int w, const char *text, uint32_t color, bool centered) {
    lv_obj_t *obj = lv_label_create(lv_screen_active());
    lv_obj_set_pos(obj, x, y);
    lv_obj_set_width(obj, w);
    lv_obj_set_style_text_color(obj, lv_color_hex(color), 0);
    lv_obj_set_style_text_align(obj, centered ? LV_TEXT_ALIGN_CENTER : LV_TEXT_ALIGN_LEFT, 0);
    lv_label_set_text(obj, text);
    return obj;
}
static lv_obj_t *button(int x, int y, int w, int h, const char *title, unsigned key, uint32_t color, bool allow) {
    lv_obj_t *btn = lv_button_create(lv_screen_active());
    lv_obj_set_pos(btn,x,y);
    lv_obj_set_size(btn,w,h);
    lv_obj_set_style_radius(btn,10,0);
    lv_obj_set_style_text_font(btn,&ui_font,0);
    lv_obj_set_style_pad_all(btn,0,0);
    lv_obj_set_style_shadow_width(btn,0,0);
    lv_obj_set_style_bg_color(btn,lv_color_hex(color),0);
    lv_obj_set_style_text_color(btn,lv_color_hex(FG),0);
    lv_obj_t *text = lv_label_create(btn);
    lv_label_set_text(text,title);
    lv_obj_center(text);
    // Keep the initial target even if a fingertip drifts across a key edge.
    // Motion uses the unexpanded rectangle and independent raw hold checks.
    lv_obj_add_flag(btn,LV_OBJ_FLAG_PRESS_LOCK);
    if (key == INPUT || key == BACK || key == SETUP || key == MANUAL ||
        key == MORE || key == RESCAN || (key >= AP0 && key <= AP3)) {
        lv_obj_set_ext_click_area(btn,2);
    }
    if ((key >= MINUS && key < PLUS+3) || direct_key(key)) {
        lv_obj_add_event_cb(btn,press,LV_EVENT_PRESSED,(void *)(uintptr_t)key);
    } else if (key != INPUT) {
        lv_obj_add_event_cb(btn,tap,LV_EVENT_CLICKED,(void *)(uintptr_t)key);
    }
    if (!allow || pending) lv_obj_add_state(btn, LV_STATE_DISABLED);
    return btn;
}
static void bar(const char *title) {
    button(8,8,62,36,T(back),BACK,PANEL,true);
    label(77,15,157,title,MINT,true);
}


static void show_text(void) {
    // Only the candidate character is visible until the multi-tap window closes.
    char shown[96];
    unsigned len = pad.length, from = len > 14 ? len-14 : 0;
    for (unsigned i=from; i<len; ++i) {
        bool visible = page == SSID || page == CODE || (i+1 == len && now_ms() < reveal_until);
        shown[i-from] = visible ? pad.text[i] : '*';
    }
    shown[len-from] = 0;
    lv_obj_set_style_text_color(entry,lv_color_hex(len ? FG : 0x9ab3cd),0);
    lv_label_set_text(entry,len ? shown : page == PASSWORD ? T(password) : "_");
    explicit_bzero(shown,sizeof shown);
}

static const unsigned layout[] = {1,2,3,4,5,6,7,8,9,STAR,0,HASH};

static void key_titles(void) {
    for (unsigned i=0; i<12; ++i) {
        unsigned digit = layout[i];
        char buf[24];
        if (digit == HASH) strcpy(buf, pad.mode == LOWER ? "# ABC" : pad.mode == UPPER ? "# 123" : "# abc");
        else if (digit == STAR) snprintf(buf,sizeof buf,"* %s", pad.mode != SYMBOL ? "@#!" :
            pad.previous == UPPER ? "ABC" : pad.previous == NUMBER ? "123" : "abc");
        else if (pad.mode == NUMBER) snprintf(buf,sizeof buf,"%u",digit);
        else if (pad.mode == SYMBOL) snprintf(buf,sizeof buf,"%s",keypad_group(&pad,digit));
        else if (digit == 0) snprintf(buf,sizeof buf,"0  %s",T(space));
        else {
            const char *keys = keypad_group(&pad,digit);
            snprintf(buf,sizeof buf,"%u  %.*s",digit,(int)strlen(keys)-1,keys);
        }
        if (key_labels[i]) lv_label_set_text(key_labels[i],buf);
    }
    lv_label_set_text(mode_label,keypad_mode(&pad));
}

static void enter_key(lv_event_t *event) {
    if (pending || dirty || page != rendered) return;
    unsigned key = (uintptr_t)lv_event_get_user_data(event);
    // Preserve physical multi-tap spacing even when several key events
    // arrive together after an LCD transfer.
    int64_t now = page==LOGIN ? key_started : now_ms();
    if (!keypad_press(&pad,key,now)) return;
    reveal_until = key < STAR ? now + TAP_MS : 0;
    if (key == HASH || key == STAR) key_titles();
    lv_label_set_text(line,form_title());
    show_text();
}

static void form(void) {
    line = label(9,3,178,form_title(),MINT,false);
    lv_label_set_long_mode(line, LV_LABEL_LONG_DOT);
    lv_obj_set_height(line,22);
    mode_label = label(188,3,46,keypad_mode(&pad),WARN,true);
    entry = label(8,27,164,"_",FG,false);
    lv_obj_set_style_bg_color(entry,lv_color_hex(0x14253b),0);
    lv_obj_set_style_bg_opa(entry,LV_OPA_COVER,0);
    lv_obj_set_style_radius(entry,7,0);
    lv_obj_set_style_pad_all(entry,7,0);
    lv_obj_set_height(entry,36);
    lv_label_set_long_mode(entry,LV_LABEL_LONG_CLIP);
    show_text();
    for (unsigned i=0;i<13;i++) {
        unsigned k = i==12 ? ERASE_CHAR : layout[i];
        bool special = k == STAR || k == HASH;
        if (special && pad.numeric) { key_labels[i] = NULL; continue; }
        int x = i==12 ? 177 : 8+76*(i%3), y = i==12 ? 27 : 68+43*(i/3);
        lv_obj_t *b = button(x,y,i==12 ? 55 : 72,i==12 ? 36 : 39,
                             i==12 ? T(del) : "",INPUT, special ? 0x174662 : PANEL,true);
        lv_obj_add_event_cb(b,enter_key,page==LOGIN ? LV_EVENT_PRESSED : LV_EVENT_CLICKED,
                            (void *)(uintptr_t)k);
        if (i<12) key_labels[i] = lv_obj_get_child(b,0);
    }
    key_titles();
    button(8,241,91,38,T(cancel),BACK,PANEL,true);
    button(104,241,128,38,page == SSID ? T(next) : page == PASSWORD ? T(connect) :
           page == CODE ? T(pair) : T(signIn),SUBMIT,BLUE,true);
}

static void networks_view(void) {
    bar(T(select));
    if (pending) {
        label(5,120,230,T(scanning),MINT,true);
        return;
    }
    if (!nets.count) label(5,103,230,s.result == SENT ? T(noWifi) : T(failedScan),WARN,true);
    unsigned pages = (nets.count+3)/4;
    for (unsigned k=0;k<4 && offset+k<nets.count;k++) {
        const AccessPoint *ap = &nets.items[offset+k];
        int top = 49 + k*41;
        lv_obj_t *b = button(8,top,224,37,ap->ssid,AP0+k,PANEL,true);
        lv_obj_t *name = lv_obj_get_child(b,0);
        lv_obj_set_size(name,174,22);
        lv_label_set_long_mode(name,LV_LABEL_LONG_DOT);
        lv_obj_align(name,LV_ALIGN_LEFT_MID,10,0);
        int strength = ap->rssi > -57 ? 3 : ap->rssi > -72 ? 2 : 1;
        for (int i=0;i<3;i++) {
            lv_obj_t *meter=lv_obj_create(b);
            lv_obj_remove_style_all(meter);
            lv_obj_remove_flag(meter,LV_OBJ_FLAG_CLICKABLE|LV_OBJ_FLAG_SCROLLABLE);
            lv_obj_set_size(meter,5,6+5*i);
            lv_obj_align(meter,LV_ALIGN_BOTTOM_RIGHT,-27+8*i,-10);
            lv_obj_set_style_bg_opa(meter,LV_OPA_COVER,0);
            lv_obj_set_style_bg_color(meter,lv_color_hex(i<strength ? MINT : 0x455972),0);
        }
    }
    label(3,212,234,s.connection==PAIRED ? T(change) : T(secured),WARN,true);
    button(8,238,73,39,T(again),RESCAN,PANEL,true);
    button(86,238,76,39,T(manual),MANUAL,PANEL,true);
    char page_num[30];
    snprintf(page_num,sizeof page_num,"%u/%u >",pages ? offset/4+1 : 0,pages);
    button(167,238,65,39,page_num,MORE,BLUE,pages>1);
}
static const char *message(void) {
    if (pending) return T(pending);
    if (page == DASH && last_jog && now_ms() < reason_until) return jog_note(last_jog);
    if (s.completed && now_ms() - s.completed_at < 1700 && s.last != LOCK && s.last != SCAN && s.last != SET_WIFI) {
        const int keys[] = {L_sent,L_refused,L_uncertain,L_cancelled};
        if (s.last==STOP_JOBS && s.result==SENT && s.arm.running) return T(finishing);
        return words[vi][keys[s.result]];
    }
    return NULL;
}

static void pose(const Arm *a, int y) {
    char buf[48];
    for (int j = 0; j < 3; j++) {
        if (a->position) snprintf(buf,sizeof buf,"%s  %.2f",axis_names[j],a->pose[j]);
        else snprintf(buf,sizeof buf,"%s  —",axis_names[j]);
        label(14,y+25*j,110,buf,FG,false);
        if (a->position) snprintf(buf,sizeof buf,"%s  %.2f°",axis_names[j+3],a->pose[j+3]);
        else snprintf(buf,sizeof buf,"%s  —",axis_names[j+3]);
        label(126,y+25*j,110,buf,FG,false);
    }
}

static void selector(int y,const char *text,bool allow) {
    button(8,y,58,46,"<",PREVIOUS,PANEL,allow);
    label(68,y+12,104,text,MINT,true);
    button(174,y,58,46,">",FOLLOWING,PANEL,allow);
}

static void clipped(int y,const char *text,uint32_t color) {
    lv_obj_t *obj=label(8,y,224,text,color,true);
    lv_obj_set_height(obj,22);
    lv_label_set_long_mode(obj,LV_LABEL_LONG_SCROLL_CIRCULAR);
}

static void draw(void) {
    if (dirty) board_reset_view(page==LOGIN);
    dirty = false;
    rendered = page;
    last_draw = now_ms();
    lv_obj_clean(lv_screen_active());
    line = entry = NULL;
    char buf[64];
    const char *msg = message();
    drawn_message = msg;
    drawn_fresh = fresh();
    drawn_arm = s.arm;
    if (page >= SSID && page <= LOGIN) {
        form();
        if (page==LOGIN) lv_refr_now(NULL);
        return;
    }
    if (page == NETWORKS) { networks_view(); return; }
    if (page == DASH) {
        bool paired = s.connection == PAIRED;
        if (paired) button(8,8,126,35,s.arm.simulated ? T(menuSim) : T(menu),MENU_KEY,BLUE,true);
        else label(12,15,132,"ELBOT  /  S3",MINT,false);
        button(141,8,91,35,T(setup),SETUP,PANEL,true);
        if (!paired) {
            const int labels[] = {L_select,L_link,L_unpaired,L_sync,L_failedJoin};
            label(8,74,224,words[vi][labels[s.connection]],FG,true);
            label(8,103,224,"192.168.1.36 : 8787",MINT,true);
            label(6,134,228,T(trusted),WARN,true);
            label(4,165,232,msg ? msg : "",WARN,true);
            if (s.connection == JOIN_FAILED && ssid[0]) {
                button(8,199,107,58,T(retry),LINK,BLUE,true);
                button(121,199,111,58,T(scan),RESCAN,PANEL,true);
            } else if (s.connection == UNPAIRED) {
                button(12,197,216,66,T(pair),LINK,BLUE,true);
            } else button(12,197,216,66,T(scan),RESCAN,BLUE,true);
            return;
        }
        bool ok = teach_enabled();
        const char *status = words[vi][conditions[fresh() ? s.arm.condition : LOST]];
        label(8,49,224,msg ? msg : status,jog_enabled() ? MINT : WARN,true);
        if (s.arm.running && program_access() && (*s.arm.running_id ||
            (*active.id && same_arm(&active_arm,&s.arm)))) {
            const char *title=*s.arm.running_id && strcmp(s.arm.running_id,active.id) ?
                              s.arm.running_id : active.name;
            clipped(74,title,FG);
            button(8,100,224,52,T(finish),END_KEY,DANGER,true);
        }
        else if (s.arm.fault[0]) label(9,85,222,s.arm.fault,WARN,true);
        else if (s.arm.condition==NOT_CONNECTED && s.pendant_link)
            button(8,84,224,60,T(armConnect),CONNECT_KEY,BLUE,link_enabled(ARM_CONNECT));
        else pose(&s.arm,78);
        if (s.arm.condition == NEED_DRIVES)
            button(8,160,108,54,"M463",DIAG,BLUE,s.engineer && fresh());
        else button(8,160,108,54,T(jog),MOVE,BLUE,jog_enabled());
        button(122,160,110,54,T(teach),STORE,PANEL,ok);
        button(8,221,108,54,"I/O",BANK,PANEL,fresh());
        button(122,221,110,54,s.engineer ? T(lock) : T(unlock),AUTH,PANEL,fresh());
    } else if (page == TOUCH_TEST) {
        bar(T(touchTest));
        snprintf(buf,sizeof buf,T(taps),taps);
        line = label(8,57,224,buf,MINT,true);
        test_label = label(6,81,228,"",MINT,true);
        entry = label(6,105,228,"",WARN,true);
        button(8,132,224,141,T(tapHere),COUNT_TAP,BLUE,true);
    } else if (page == SETTINGS) {
        bar(T(setup));
        button(10,52,220,44,T(scan),RESCAN,BLUE,true);
        button(10,103,220,44,T(touchTest),TEST_TOUCH,PANEL,true);
        button(10,154,220,44,T(language),LANGUAGE,PANEL,true);
        line=label(4,201,232,T(holdRelease),WARN,true);
        button(10,225,220,49,T(forget),CLEAR,DANGER,true);
    } else if (page == JOG_PAGE) {
        const char *groups[] = {T(xyz),T(rotate),"J1 - J3","J4 - J6"};
        button(8,7,55,38,T(back),BACK,PANEL,true);
        button(69,7,77,38,groups[group],GROUP,PANEL,true);
        snprintf(buf,sizeof buf,"%u %s",speed,group ? "°/s" : "mm/s");
        button(152,7,80,38,buf,FEED,speed > 5 ? DANGER : PANEL,true);
        line = label(4,50,232,T(hold),MINT,true);
        for (int k = 0; k < 3; k++) {
            int y = 72 + 62*k, a = 3*group+k;
            snprintf(buf,sizeof buf,"%s  -",axis_names[a]);
            button(4,y,82,58,buf,MINUS+k,BLUE,jog_enabled());
            snprintf(buf,sizeof buf,"%s  +",axis_names[a]);
            button(154,y,82,58,buf,PLUS+k,BLUE,jog_enabled());
            axis_value[k] = label(86,y+19,68,axis_names[a],FG,true);
            lv_label_set_long_mode(axis_value[k],LV_LABEL_LONG_CLIP);
        }
        snprintf(buf,sizeof buf,T(window),JOG_MAX_MS/1000);
        label(2,257,236,buf,WARN,true);
    } else if (page==MENU_PAGE) {
        bar(T(menu));
        button(8,50,224,40,T(machine),ROBOT_KEY,PANEL,fresh());
        button(8,96,224,40,T(programs),PROGRAM_KEY,PANEL,fresh());
        button(8,142,224,40,T(pick),GRID_KEY,BLUE,enabled());
        button(8,188,224,40,T(logs),LOG_KEY,PANEL,fresh());
        button(8,234,224,42,pending ? T(pending) : T(armDisconnect),DISCONNECT_KEY,DANGER,link_enabled(ARM_DISCONNECT));
    } else if (page==MACHINE) {
        bar(T(machine));
        line=label(5,51,230,msg ? msg : words[vi][conditions[fresh()?s.arm.condition:LOST]],MINT,true);
        label(4,77,232,T(moveWarn),WARN,true);
        button(8,106,108,52,T(goHome),HOME_KEY,BLUE,fresh() && permitted(GO_HOME,&s.arm));
        button(122,106,110,52,T(enable),ENABLE_KEY,PANEL,motor_enabled(POWER_ON));
        label(6,165,228,T(support),WARN,true);
        button(8,211,224,62,T(supported),RELEASE_KEY,DANGER,motor_enabled(POWER_OFF));
    } else if (page==IO) {
        bar(T(outputs));
        snprintf(buf,sizeof buf,"T%d / D%d",pin/8,pin%8);
        selector(51,buf,true);
        int value=s.arm.outputs[pin];
        const char *mode=pin>=8 ? "T1" : s.arm.mode==1 ? "PNP (+24 V)" : s.arm.mode==2 ? "NPN (0 V)" : T(mode);
        snprintf(buf,sizeof buf,"%s   •   %s",mode,value<0?"?":value?T(on):T(off));
        label(4,103,232,buf,MINT,true);
        line=label(4,128,232,msg ? msg : T(warning),WARN,true);
        bool can=io_enabled() && (s.arm.mode || pin>=8) && value!=-2;
        // Keep both writes away from the dashboard I/O button.
        button(8,154,108,55,T(off),OFF,PANEL,can && value!=0);
        button(122,154,110,55,T(on),ON,BLUE,can && value!=1);
        button(8,222,108,46,T(read),READ,PANEL,io_enabled() && pin<8);
        button(122,222,110,46,T(inputs),IN_KEY,PANEL,true);
    } else if (page==IN_PAGE) {
        bar(T(inputs));
        for(int k=0;k<12;k++) {
            int v=s.arm.inputs[k];
            snprintf(buf,sizeof buf,"T%d I%d   %s",k/10,k%10,v==-2?"—":v<0?"?":v?"1":"0");
            label(8+114*(k%2),52+26*(k/2),108,buf,v==1?MINT:FG,true);
        }
        button(8,215,224,54,msg?msg:T(readPins),READ_INPUTS,BLUE,enabled());
    } else if (page==POINTS) {
        bar(T(teach));
        pose(&s.arm,48);
        snprintf(buf,sizeof buf,"P%d",point);
        selector(125,buf,true);
        line=label(4,177,232,msg?msg:T(savePoint),WARN,true);
        snprintf(buf,sizeof buf,"%s P%d",T(save),point);
        button(8,205,224,62,buf,SAVE_POINT,BLUE,teach_enabled());
    } else if (page==PROGRAM_PAGE) {
        bar(T(programs));
        bool have=!pending && *s.program.id && s.program_count && slot<s.program_count;
        snprintf(buf,sizeof buf,"%d / %u",have?slot+1:0,s.program_count);
        selector(49,buf,s.program_count>1);
        clipped(102,have?s.program.name:pending?T(pending):T(none),FG);
        snprintf(buf,sizeof buf,"r%.0f  %s",s.program.revision,selected_running() ? T(running) : T(moveWarn));
        bool check=s.last==DRY_CHECK;
        line=label(6,127,228,check ? (s.result==SENT?T(passed):T(failed)) : msg?msg:have?buf:"",WARN,true);
        button(8,156,108,46,T(refresh),PROGRAM_KEY,PANEL,fresh());
        button(122,156,110,46,T(dry),DRY_KEY,PANEL,have && program_ready());
        if (s.arm.running)
            button(8,214,224,56,T(finish),END_KEY,DANGER,have && program_access() && selected_running());
        else button(8,214,224,56,T(run),RUN_KEY,BLUE,have && program_ready() &&
                    (!check || s.result==SENT) && !(s.last==STOP_JOBS && msg));
    } else if (page==LOG_PAGE) {
        bar(T(logs));
        if (pending || !*s.log[0]) label(6,95,228,pending?T(pending):T(none),WARN,true);
        else for(int k=0;k<6;k++) clipped(52+27*k,s.log[k],k?FG:MINT);
        button(8,220,224,50,T(refresh),LOG_KEY,PANEL,fresh());
    } else if (page==GRID_PAGE) {
        bar(T(pick));
        const char *names[]={T(rows),T(columns),"X mm","Y mm",T(lift),T(grip),"mm/s"};
        int values[]={grid.rows,grid.cols,grid.dx,grid.dy,grid.lift,grid.pin,grid.feed};
        bool usable=s.arm.outputs[grid.pin]!=-2 && (grid.pin>=8 || s.arm.mode);
        line=label(5,52,230,pending?T(pending):!points_loaded?T(noPoints):s.last==OPERATE && msg?msg:T(matrixHint),MINT,true);
        snprintf(buf,sizeof buf,"%d / 7   %s",field+1,names[field]);
        label(8,80,224,buf,FG,true);
        if (field==5) snprintf(buf,sizeof buf,"T%d D%d",grid.pin/8,grid.pin%8);
        else snprintf(buf,sizeof buf,"%d",values[field]);
        selector(106,buf,points_loaded);
        snprintf(buf,sizeof buf,"%d x %d    X%+d    Y%+d",grid.rows,grid.cols,grid.dx,grid.dy);
        label(5,164,230,buf,FG,true);
        snprintf(buf,sizeof buf,"Z+%d   T%d D%d   %d mm/s",grid.lift,grid.pin/8,grid.pin%8,grid.feed);
        label(5,188,230,usable?buf:T(checkMode),WARN,true);
        button(8,220,108,52,T(next),FIELD_KEY,PANEL,points_loaded);
        button(122,220,110,52,T(save),SAVE_GRID,BLUE,points_loaded && usable && enabled());
    }
}

static void finish_touch(void) {
    if (page==JOG_PAGE || rendered!=page || dirty || pending || !gesture) return;
    JogReason end=board_touch_end();
    bool long_press=action_key==RELEASE_KEY || action_key==CLEAR;
    if (end==JOG_NONE || end==JOG_TAP_WAIT || finger) {
        if (long_press && line && end==JOG_NONE) {
            int64_t elapsed=now_ms()-selected.pressed;
            char note[64];
            if (elapsed>=RELEASE_HOLD_MS) snprintf(note,sizeof note,"%s",T(liftRelease));
            else snprintf(note,sizeof note,T(holdProgress),elapsed/1000.0);
            if (strcmp(note,lv_label_get_text(line))) lv_label_set_text(line,note);
        }
        return;
    }
    if (end==(long_press ? RELEASE_CONFIRMED : TOUCH_CONFIRMED) && action_available(action_key)) {
        selected.pressed=now_ms();
        // Only a completed hold on the explicit arm-supported button can
        // acknowledge support. The host still requires its one-use review.
        selected.supported=action_key==RELEASE_KEY;
        waiting=s.completed;
        Job job={.kind=action_key==CLEAR ? FORGET : OPERATE,.intent=selected};
        pending=submit(&job);
        if (pending) {
            if (line) lv_label_set_text(line,T(pending));
            return;
        }
    }
    gesture=0;
    if (line) lv_label_set_text(line,long_press ? T(holdRelease) : T(touchAgain));
}

static void update(void) {
    Status next = latest();
    bool changed = strcmp(s.arm.project,next.arm.project) || strcmp(s.arm.id,next.arm.id) ||
                   strcmp(s.arm.link,next.arm.link) || s.arm.simulated != next.arm.simulated;
    if (next.connection != s.connection || next.engineer != s.engineer ||
        next.pendant_jog != s.pendant_jog || next.pendant_io != s.pendant_io ||
        next.pendant_motors != s.pendant_motors || next.pendant_teach != s.pendant_teach ||
        next.pendant_link != s.pendant_link || next.pendant_programs != s.pendant_programs || changed) {
        if (page != SETTINGS && page != TOUCH_TEST && page != NETWORKS && page != SSID && page != PASSWORD)
            go(DASH);
    }
    if (pending && next.completed != waiting) {
        pending = false;
        if (next.jog_reason) jog_notice(next.jog_reason);
        else last_jog = JOG_NONE;
        if (next.last == SCAN) scan_results(&nets);
        if (next.last==OPERATE && selected.action==ARM_DISCONNECT) go(DASH);
        if (next.last==READ_POINTS) {
            points_loaded=next.result==SENT;
            if (points_loaded) memcpy(grid.points,next.grid.points,sizeof grid.points);
        }
        if (page==PROGRAM_PAGE && next.last==OPERATE && selected.action==RUN_JOB && next.result==SENT) {
            active=selected.program;
            active_arm=selected.shown;
            go(DASH);
        }
        gesture=0;
        if (page!=JOG_PAGE) dirty=true;
    }
    s = next;
    if (!s.arm.running || changed) active=(Program){0};
    if (first_status && s.initialized) {
        first_status = false;
        if (s.connection == WIFI_SETUP && page == DASH && !pending) start_scan();
    }
    if (page >= SSID && page <= LOGIN && rendered == page && reveal_until && now_ms() >= reveal_until) {
        reveal_until = 0;
        show_text();
    }
    // A fresh post-stop snapshot can still show the arm settling. Keep
    // the view briefly, without accepting another press until READY.
    bool settling = fresh() && s.arm.condition == BUSY && s.last == OPERATE &&
                    s.jog_reason && now_ms()-s.completed_at < STALE_MS;
    if (!pending && page == JOG_PAGE && !jog_enabled() && !settling) go(DASH);
    if (!pending && ((page==POINTS && !teach_enabled()) || (page==GRID_PAGE && !enabled()))) go(DASH);
    finish_touch();
    if (page == TOUCH_TEST && rendered == page && test_label) {
        char test[48], note[64];
        snprintf(test,sizeof test,T(testHold),(finger ? now_ms()-test_start : test_ms)/1000.0);
        snprintf(note,sizeof note,"BOOT %s    %s",boot_down() ? "OK" : "—",test);
        if (strcmp(lv_label_get_text(test_label),note)) lv_label_set_text(test_label,note);
        snprintf(note,sizeof note,T(jogTest),board_touch_drops()-test_drops);
        if (strcmp(lv_label_get_text(entry),note)) lv_label_set_text(entry,note);
    }
    if (page == JOG_PAGE && rendered == page && line) {
        int64_t elapsed = now_ms() - jog_start;
        if (gesture && elapsed >= JOG_MAX_MS) {
            atomic_store(&gesture, 0);
            jog_notice(JOG_LIMIT);
        }
        char timer[64];
        const char *note = jog_note(last_jog);
        if (pending && gesture) {
            snprintf(timer,sizeof timer,T(held),elapsed/1000.0);
            note = timer;
        } else if (pending && !last_jog) note = T(pending);
        else if (!pending && settling) note = T(jogBusy);
        if (strcmp(lv_label_get_text(line),note)) {
            lv_label_set_text(line,note);
            lv_obj_set_style_text_color(line,lv_color_hex(last_jog > JOG_RELEASE ? WARN : MINT),0);
        }
        for (unsigned j = 0; j < 3; j++) {
            char number[20] = "";
            if (pending) {
                int64_t age = now_ms() - s.sample.sampled;
                if (s.sample.gesture != touch_id || age < 0 || age >= SAMPLE_MS)
                    strcpy(number,"—");
                else if (group < 2) snprintf(number,sizeof number,"%.1f",s.sample.pose[3*group+j]);
                else if (s.sample.joints_known) snprintf(number,sizeof number,"%.1f",s.sample.joints[3*(group-2)+j]);
                else strcpy(number,"—");
            } else if (!fresh()) strcpy(number,"—");
            else if (group < 2 && s.arm.position) snprintf(number,sizeof number,"%.1f",s.arm.pose[3*group+j]);
            else if (group >= 2 && s.arm.joints_known) snprintf(number,sizeof number,"%.1f",s.arm.joints[3*(group-2)+j]);
            else snprintf(number,sizeof number,"%s",axis_names[3*group+j]);
            if (strcmp(lv_label_get_text(axis_value[j]),number)) lv_label_set_text(axis_value[j],number);
        }
    }
    bool periodic = (page == DASH || page == POINTS || page == IO || page>=MENU_PAGE) && now_ms()-last_draw > 600;
    if (!finger && !gesture && periodic && !dirty) {
        last_draw = now_ms();
        if (drawn_message != message() || drawn_fresh != fresh() ||
            memcmp(&drawn_arm,&s.arm,sizeof drawn_arm)) draw();
    } else if (!finger && dirty) draw();
}

void app_main(void) {
    board_init();
    network_init();
    lv_obj_t *root = lv_screen_active();
    lv_obj_set_style_bg_color(root, lv_color_hex(BG), 0);
    lv_obj_set_style_text_font(root, &ui_font, 0);
    lv_obj_remove_flag(root, LV_OBJ_FLAG_SCROLLABLE);
    lv_theme_default_init(lv_display_get_default(),lv_palette_main(LV_PALETTE_BLUE),
                          lv_palette_main(LV_PALETTE_CYAN),true,&ui_font);
    bool announced = false;
    for (;;) {
        lv_timer_handler();
        update();
        if (!announced && !first_status && now_ms() > 1200) {
            puts("DX_PENDANT_UI_READY");
            announced = true;
        }
        sleep_ms(3);
    }
}
