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

typedef enum { DASH, SETTINGS, TOUCH_TEST, NETWORKS, SSID, PASSWORD, CODE, LOGIN, JOG_PAGE, IO, POINTS, REVIEW, ERASE, MENU_PAGE, MACHINE, PROGRAM_PAGE, LOG_PAGE, GRID_PAGE, SUPPORT, IN_PAGE } Page;
typedef enum { BACK, SETUP, LANGUAGE, LINK, AUTH, MOVE, BANK, STORE, GROUP, FEED,
               DIAG, READ, ON, OFF, SAVE_POINT, OK, CLEAR, ERASE_NOW, SUBMIT, RESCAN, MANUAL, MORE, INPUT, AP0, AP1, AP2, AP3, TEST_TOUCH, COUNT_TAP, MINUS=30, PLUS=40,
               MENU_KEY=50, ROBOT_KEY, PROGRAM_KEY, LOG_KEY, GRID_KEY, PREVIOUS, FOLLOWING, HOME_KEY,
               ENABLE_KEY, RELEASE_KEY, SUPPORTED, RUN_KEY, END_KEY, DRY_KEY, FIELD_KEY, SAVE_GRID, IN_KEY, READ_INPUTS } Key;
static Page page, rendered;
static Status s;
static bool first_status = true, vi = false, dirty = true, pending, finger;
static unsigned group, speed = 20, waiting, touch_id;
static int64_t last_draw, review_start;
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
static Intent reviewed;
static Page review_parent;
static int64_t confirm_start;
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
    if (page==REVIEW) return; // The raw touch tracker validates each confirmation.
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

static bool jog_enabled(void) {
    return fresh() && (s.engineer || s.pendant_jog) && s.arm.condition == READY;
}

static void enqueue(Job job) {
    waiting = s.completed;
    pending = submit(&job);
    if (page != JOG_PAGE) dirty = true;
}

static bool can_review(void) {
    return fresh() && s.engineer && same_arm(&reviewed.shown,&s.arm) &&
           permitted(reviewed.action,&s.arm) && reviewed.shown.condition==s.arm.condition &&
           (reviewed.action!=POWER_OFF || (reviewed.supported && s.pendant_jog));
}

static void press(lv_event_t *event) {
    if (page == JOG_PAGE ? !jog_enabled() : !can_review()) return;
    if (pending || dirty || page != rendered || !finger) return;
    unsigned key = (uintptr_t)lv_event_get_user_data(event);
    Intent intent = {0};
    if (page == JOG_PAGE && key >= MINUS && key < PLUS+3) {
        intent.action = JOG;
        intent.axis = group * 3 + key % 10;
        intent.direction = key >= PLUS ? 1 : -1;
        intent.speed = speed;
        intent.shown = s.arm;
    } else if (page == REVIEW && key == OK && now_ms()-review_start < 10000) {
        intent = reviewed;
    } else return;
    lv_obj_get_coords(lv_event_get_target_obj(event), &hit);
    TouchMode mode=intent.action==JOG ? TOUCH_JOG : intent.action==POWER_OFF ? TOUCH_RELEASE : TOUCH_REVIEW;
    if (!board_begin_hold(&hit,mode)) {
        if (page==REVIEW && line) lv_label_set_text(line,T(touchAgain));
        if (intent.action == JOG) jog_notice(JOG_REARM);
        return;
    }
    intent.pressed = now_ms();
    if (page == JOG_PAGE) {
        jog_start = intent.pressed;
        last_jog = JOG_NONE;
    }
    if (!++touch_id) ++touch_id;
    intent.gesture = touch_id;
    atomic_store(&last_sample, (uint32_t)intent.pressed);
    atomic_store(&gesture, touch_id);
    if (page==REVIEW) {
        confirm_start=intent.pressed;
        return;
    }
    enqueue((Job){.kind=OPERATE, .intent=intent});
    if (!pending) {
        atomic_store(&gesture, 0);
        if (intent.action == JOG) jog_notice(JOG_BUSY);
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

static void review_action(Action action, bool on) {
    reviewed=(Intent){.action=action,.shown=s.arm,.pin=pin,.on=on,.point=action==RUN_JOB ? slot : point,
                      .program=s.program,.grid=grid,.supported=page==SUPPORT && action==POWER_OFF};
    if (can_review()) {
        review_start=now_ms();
        review_parent=page==SUPPORT ? MACHINE : page;
        go(REVIEW);
    }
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
    if (pending || dirty || page != rendered) return;
    unsigned k = (uintptr_t)lv_event_get_user_data(event);
    switch (k) {
        case BACK: go(page==REVIEW ? review_parent : page==SUPPORT ? MACHINE : page == TOUCH_TEST ? SETTINGS : page == PASSWORD && nets.count ? NETWORKS : DASH); break;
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
        case HOME_KEY: review_action(GO_HOME,false); break;
        case ENABLE_KEY: review_action(POWER_ON,false); break;
        case RELEASE_KEY: if (enabled() && s.pendant_jog) { review_start=now_ms(); go(SUPPORT); } break;
        case SUPPORTED: if(page==SUPPORT) review_action(POWER_OFF,false); break;
        case RUN_KEY: if (*s.program.id) review_action(RUN_JOB,false); break;
        case END_KEY:
            enqueue((Job){.kind=STOP_JOBS,.intent={.shown=s.arm,.program=page==PROGRAM_PAGE ? s.program : active}});
            break;
        case DRY_KEY: request_data(DRY_CHECK); break;
        case SAVE_GRID: if (points_loaded) review_action(MAKE_GRID,false); break;
        case STORE: if (enabled()) go(POINTS); break;
        case DIAG:
            if (fresh() && s.engineer && s.arm.condition == NEED_DRIVES)
                enqueue((Job){.kind=DRIVES, .intent.shown=s.arm});
            break;
        case READ: if (enabled()) enqueue((Job){.kind=MODE, .intent.shown=s.arm}); break;
        case ON: case OFF: review_action(DIGITAL,k==ON); break;
        case SAVE_POINT: review_action(TEACH,false); break;
        case CLEAR: go(ERASE); break;
        case ERASE_NOW: if (page == ERASE) enqueue((Job){.kind=FORGET}); break;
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
    if ((key >= MINUS && key < PLUS+3) || key == OK) {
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
        bool ok = enabled();
        const char *status = words[vi][conditions[fresh() ? s.arm.condition : LOST]];
        label(8,49,224,msg ? msg : status,jog_enabled() ? MINT : WARN,true);
        if (s.arm.running && *active.id && same_arm(&active_arm,&s.arm) && s.engineer)
            button(8,87,224,56,T(finish),END_KEY,DANGER,true);
        else if (s.arm.fault[0]) label(9,85,222,s.arm.fault,WARN,true);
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
    } else if (page == SETTINGS || page == ERASE) {
        bar(T(setup));
        if (page == SETTINGS) {
            button(10,54,220,49,T(scan),RESCAN,BLUE,true);
            button(10,111,220,49,T(touchTest),TEST_TOUCH,PANEL,true);
            button(10,168,220,49,T(language),LANGUAGE,PANEL,true);
            button(10,225,220,49,T(forget),CLEAR,PANEL,true);
        } else {
            label(5,62,230,"192.168.1.36 : 8787",MINT,true);
            label(5,88,230,T(trusted),WARN,true);
            label(5,136,230,T(erase),FG,true);
            button(10,198,220,53,T(apply),ERASE_NOW,DANGER,true);
        }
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
        button(8,54,224,48,T(machine),ROBOT_KEY,PANEL,fresh());
        button(8,110,224,48,T(programs),PROGRAM_KEY,PANEL,fresh());
        button(8,166,224,48,T(pick),GRID_KEY,BLUE,enabled());
        button(8,222,224,48,T(logs),LOG_KEY,PANEL,fresh());
    } else if (page==MACHINE) {
        bar(T(machine));
        label(5,57,230,msg ? msg : s.engineer ? words[vi][conditions[fresh()?s.arm.condition:LOST]] : T(unlock),MINT,true);
        button(8,90,224,50,T(goHome),HOME_KEY,BLUE,s.engineer && fresh() && permitted(GO_HOME,&s.arm));
        button(8,151,224,50,T(enable),ENABLE_KEY,PANEL,s.engineer && fresh() && permitted(POWER_ON,&s.arm));
        button(8,221,224,50,T(release),RELEASE_KEY,DANGER,enabled() && s.pendant_jog && s.arm.motors==1);
    } else if (page==SUPPORT) {
        bar(T(release));
        label(12,76,216,T(support),WARN,true);
        button(8,202,224,62,T(supported),SUPPORTED,DANGER,enabled() && s.pendant_jog);
    } else if (page==IO) {
        bar(T(outputs));
        snprintf(buf,sizeof buf,"T%d / D%d",pin/8,pin%8);
        selector(51,buf,true);
        label(4,104,232,pin>=8 ? "T1" : s.arm.mode==1 ? "PNP (+24 V)" : s.arm.mode==2 ? "NPN (0 V)" : T(mode),MINT,true);
        int value=s.arm.outputs[pin];
        snprintf(buf,sizeof buf,"%s   %s",T(readback),value<0?"?":value?T(on):T(off));
        label(4,129,232,msg ? msg : buf,FG,true);
        button(8,158,108,46,T(read),READ,PANEL,enabled() && pin<8);
        button(122,158,110,46,T(inputs),IN_KEY,PANEL,true);
        bool can=enabled() && (s.arm.mode || pin>=8) && value!=-2;
        button(8,214,108,56,T(off),OFF,PANEL,can && value!=0);
        button(122,214,110,56,T(on),ON,BLUE,can && value!=1);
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
        pose(&s.arm,56);
        snprintf(buf,sizeof buf,"P%d",point);
        selector(142,buf,true);
        button(8,206,224,62,T(save),SAVE_POINT,BLUE,enabled());
    } else if (page==PROGRAM_PAGE) {
        bar(T(programs));
        bool have=!pending && *s.program.id && s.program_count && slot<s.program_count;
        snprintf(buf,sizeof buf,"%d / %u",have?slot+1:0,s.program_count);
        selector(49,buf,s.program_count>1);
        clipped(102,have?s.program.name:pending?T(pending):T(none),FG);
        snprintf(buf,sizeof buf,"r%.0f  %s",s.program.revision,s.arm.running ? T(running) : "");
        bool check=s.last==DRY_CHECK;
        label(6,127,228,check ? (s.result==SENT?T(passed):T(failed)) : msg?msg:have?buf:"",WARN,true);
        button(8,156,108,46,T(refresh),PROGRAM_KEY,PANEL,fresh());
        button(122,156,110,46,T(dry),DRY_KEY,PANEL,have && enabled());
        if (s.arm.running)
            button(8,214,224,56,T(finish),END_KEY,DANGER,have && s.engineer && s.program_running);
        else button(8,214,224,56,T(run),RUN_KEY,BLUE,have && enabled() && (!check || s.result==SENT));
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
        label(5,52,230,pending?T(pending):!points_loaded?T(noPoints):T(matrixHint),MINT,true);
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
    } else if (page==REVIEW) {
        bar(reviewed.action==MAKE_GRID ? T(save) : T(apply));
        if (reviewed.action==DIGITAL) {
            snprintf(buf,sizeof buf,"T%d / D%d   %s   %s",reviewed.pin/8,reviewed.pin%8,
                     reviewed.pin>=8?"":reviewed.shown.mode==1?"PNP":"NPN",reviewed.on?T(on):T(off));
            label(5,73,230,buf,FG,true);
            label(5,112,230,T(warning),WARN,true);
        } else if (reviewed.action==TEACH) {
            char key[16];
            snprintf(key,sizeof key,"P%d",reviewed.point);
            snprintf(buf,sizeof buf,T(replace),key);
            label(5,49,230,buf,WARN,true);
            pose(&reviewed.shown,79);
        } else if (reviewed.action==MAKE_GRID) {
            Grid *g=&reviewed.grid;
            for (int p=0;p<2;p++) {
                snprintf(buf,sizeof buf,"P%d   %.1f   %.1f   %.1f",p+1,g->points[p][0],g->points[p][1],g->points[p][2]);
                clipped(47+22*p,buf,FG);
            }
            snprintf(buf,sizeof buf,"%d x %d    X%+d    Y%+d",g->rows,g->cols,g->dx,g->dy);
            label(5,91,230,buf,FG,true);
            snprintf(buf,sizeof buf,"Z+%d   T%d D%d   %d mm/s",g->lift,g->pin/8,g->pin%8,g->feed);
            label(5,113,230,buf,FG,true);
            label(5,136,230,T(saveOnly),WARN,true);
        } else if (reviewed.action==RUN_JOB) {
            clipped(60,reviewed.program.name,FG);
            snprintf(buf,sizeof buf,"%s  #%d   r%.0f",T(run),reviewed.point+1,reviewed.program.revision);
            label(5,91,230,buf,FG,true);
            label(5,124,230,T(moveWarn),WARN,true);
        } else {
            label(5,54,230,reviewed.action==GO_HOME?T(goHome):reviewed.action==POWER_ON?T(enable):T(release),FG,true);
            label(8,85,224,reviewed.action==POWER_OFF?T(support):T(moveWarn),WARN,true);
        }
        line=label(5,168,230,reviewed.action==POWER_OFF ? T(holdRelease) : T(confirm),MINT,true);
        button(12,203,216,60,T(apply),OK,DANGER,can_review());
    }
}

static void confirm_touch(void) {
    if (page!=REVIEW || rendered!=page || dirty || pending || !gesture || !line) return;
    JogReason end=board_touch_end();
    bool release=reviewed.action==POWER_OFF;
    if (end==JOG_NONE || end==JOG_TAP_WAIT || finger) {
        if (release && end==JOG_NONE) {
            int64_t elapsed=now_ms()-confirm_start;
            char note[64];
            if (elapsed>=RELEASE_HOLD_MS) snprintf(note,sizeof note,"%s",T(liftRelease));
            else snprintf(note,sizeof note,T(holdProgress),elapsed/1000.0);
            if (strcmp(note,lv_label_get_text(line))) lv_label_set_text(line,note);
        }
        return;
    }
    if (end==(release ? RELEASE_CONFIRMED : TOUCH_CONFIRMED) && can_review()) {
        reviewed.pressed=now_ms();
        reviewed.gesture=gesture;
        waiting=s.completed;
        Job command={.kind=OPERATE,.intent=reviewed};
        pending=submit(&command);
        if (pending) {
            lv_label_set_text(line,T(pending));
            return;
        }
    }
    gesture=0;
    lv_label_set_text(line,release ? T(holdRelease) : T(touchAgain));
}

static void update(void) {
    Status next = latest();
    bool changed = strcmp(s.arm.project,next.arm.project) || strcmp(s.arm.id,next.arm.id) ||
                   strcmp(s.arm.link,next.arm.link) || s.arm.simulated != next.arm.simulated;
    if (next.connection != s.connection || next.engineer != s.engineer ||
        next.pendant_jog != s.pendant_jog || changed) {
        if (page != SETTINGS && page != TOUCH_TEST && page != ERASE && page != NETWORKS && page != SSID && page != PASSWORD)
            go(DASH);
    }
    if (pending && next.completed != waiting) {
        pending = false;
        if (next.jog_reason) jog_notice(next.jog_reason);
        else last_jog = JOG_NONE;
        if (next.last == SCAN) scan_results(&nets);
        if (next.last==READ_POINTS) {
            points_loaded=next.result==SENT;
            if (points_loaded) memcpy(grid.points,next.grid.points,sizeof grid.points);
        }
        if (page==REVIEW && reviewed.action==RUN_JOB && next.result==SENT) {
            active=reviewed.program;
            active_arm=reviewed.shown;
        }
        if (page==REVIEW) {
            gesture=0;
            if (next.result==SENT) go(reviewed.action==RUN_JOB || reviewed.action==MAKE_GRID ? DASH : review_parent);
            else if (next.result==UNCERTAIN) go(DASH);
            else if (reviewed.action==POWER_OFF) go(MACHINE);
            else if (line) lv_label_set_text(line,next.result==CANCELLED ? T(cancelled) : T(refused));
        }
        if (page == JOG_PAGE) atomic_store(&gesture, 0);
        else if (page!=REVIEW) dirty = true;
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
    if (!pending && (page==REVIEW || page==SUPPORT) && now_ms()-review_start >= 10000)
        go(page==SUPPORT ? MACHINE : review_parent);
    // A fresh post-stop snapshot can still show the arm settling. Keep
    // the view briefly, without accepting another press until READY.
    bool settling = fresh() && s.arm.condition == BUSY && s.last == OPERATE &&
                    s.jog_reason && now_ms()-s.completed_at < STALE_MS;
    if (!pending && page == JOG_PAGE && !jog_enabled() && !settling) go(DASH);
    if (!pending && ((!enabled() && (page==POINTS || page==SUPPORT || page==GRID_PAGE)) ||
                     (page==REVIEW && !can_review()))) go(DASH);
    confirm_touch();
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
    if (!finger && periodic && !dirty) {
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
