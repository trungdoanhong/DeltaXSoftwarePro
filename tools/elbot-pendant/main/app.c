#include "board.h"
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

typedef enum { DASH, SETTINGS, SSID, PASSWORD, CODE, LOGIN, JOG_PAGE, IO, POINTS, REVIEW, ERASE } Page;
typedef enum { BACK, SETUP, LANGUAGE, LINK, AUTH, MOVE, BANK, STORE, GROUP, FEED,
               DIAG, READ, ON, OFF, P1, P2, OK, CLEAR, ERASE_NOW, SUBMIT, MINUS=30, PLUS=40 } Key;
static Page page, rendered;
static Status s;
static bool vi = true, dirty = true, pending, finger, boot_released;
static unsigned group, speed = 1, waiting, touch_id;
static int64_t last_draw, review_start;
static char ssid[33];
static lv_obj_t *entry, *line, *axis_value[3];
static Intent reviewed;
static lv_area_t hit;
static atomic_uint gesture;
static atomic_uint last_sample;
static const char *axis_names[] = {"X","Y","Z","W","U","V","J1","J2","J3","J4","J5","J6"};
static const int conditions[] = {L_unknown,L_single,L_disconnected,L_drive,L_busy,L_home,L_drives,L_ready};

Contact current_contact(void) {
    unsigned g = atomic_load(&gesture);
    unsigned t = atomic_load(&last_sample);
    int64_t now = now_ms();
    return (Contact){now - (uint32_t)((uint32_t)now-t), g, boot_down()};
}

void touch_sample(bool down, int x, int y) {
    finger = down;
    if (!down && !boot_down()) boot_released = true;
    if (!atomic_load(&gesture)) return;
    if (!down || !boot_down() || x < hit.x1 || y < hit.y1 || x > hit.x2 || y > hit.y2) {
        atomic_store(&gesture, 0);
    } else {
        atomic_store(&last_sample, (uint32_t)now_ms());
    }
}

static void go(Page next) {
    atomic_store(&gesture, 0);
    page = next;
    dirty = true;
}

static bool fresh(void) {
    return s.connection == PAIRED && s.updated && now_ms() - s.updated < STALE_MS;
}
static bool enabled(void) { return fresh() && s.engineer && s.arm.condition == READY; }

static void enqueue(Job job) {
    waiting = s.completed;
    pending = submit(&job);
    dirty = true;
}

static void press(lv_event_t *event) {
    if (!enabled() || pending || dirty || page != rendered || !boot_released || !boot_down() || !finger)
        return;
    unsigned key = (uintptr_t)lv_event_get_user_data(event);
    Intent intent = {0};
    if (page == JOG_PAGE && key >= MINUS) {
        intent.action = JOG;
        intent.axis = group * 3 + key % 10;
        intent.direction = key >= PLUS ? 1 : -1;
        intent.speed = speed;
        intent.shown = s.arm;
    } else if (page == REVIEW && key == OK && now_ms()-review_start < 10000) {
        intent = reviewed;
    } else return;
    boot_released = false;
    lv_obj_get_coords(lv_event_get_target_obj(event), &hit);
    intent.pressed = now_ms();
    if (!++touch_id) ++touch_id;
    intent.gesture = touch_id;
    atomic_store(&last_sample, (uint32_t)intent.pressed);
    atomic_store(&gesture, touch_id);
    enqueue((Job){.kind=OPERATE, .intent=intent});
}

static void send_form(void) {
    const char *text = lv_textarea_get_text(entry);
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
        lv_label_set_text(line, T(invalid));
        return;
    }
    strcpy(job.secret, text);
    lv_textarea_set_text(entry, "");
    enqueue(job);
    explicit_bzero(&job, sizeof job);
    go(DASH);
}

static void tap(lv_event_t *event) {
    if (pending || dirty || page != rendered) return;
    unsigned k = (uintptr_t)lv_event_get_user_data(event);
    switch (k) {
        case BACK: go(DASH); break;
        case SETUP: go(SETTINGS); break;
        case LANGUAGE: vi = !vi; go(DASH); break;
        case LINK: go(s.connection == UNPAIRED ? CODE : SSID); break;
        case AUTH:
            if (s.engineer) enqueue((Job){.kind=LOCK});
            else if (fresh()) go(LOGIN);
            break;
        case SUBMIT: send_form(); break;
        case MOVE: if (enabled()) {group = 0; speed = 1; go(JOG_PAGE);} break;
        case GROUP: group = (group + 1) % 4; go(JOG_PAGE); break;
        case FEED: speed = speed == 1 ? 2 : speed == 2 ? 5 : 1; go(JOG_PAGE); break;
        case BANK: if (fresh()) go(IO); break;
        case STORE: if (enabled()) go(POINTS); break;
        case DIAG:
            if (fresh() && s.engineer && s.arm.condition == NEED_DRIVES)
                enqueue((Job){.kind=DRIVES, .intent.shown=s.arm});
            break;
        case READ: if (enabled()) enqueue((Job){.kind=MODE, .intent.shown=s.arm}); break;
        case ON: case OFF: case P1: case P2:
            if (!enabled()) break;
            reviewed = (Intent){.action=page == IO ? DIGITAL : TEACH, .point=k == P1 ? 1 : 2,
                                .on=k == ON, .shown=s.arm};
            review_start = now_ms();
            go(REVIEW);
            break;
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
static void button(int x, int y, int w, int h, const char *title, unsigned key, uint32_t color, bool allow) {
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
    if (key >= MINUS || key == OK) {
        lv_obj_remove_flag(btn,LV_OBJ_FLAG_PRESS_LOCK);
        lv_obj_add_event_cb(btn,press,LV_EVENT_PRESSED,(void *)(uintptr_t)key);
    } else {
        lv_obj_add_event_cb(btn,tap,LV_EVENT_CLICKED,(void *)(uintptr_t)key);
    }
    if (!allow || pending) lv_obj_add_state(btn, LV_STATE_DISABLED);
}
static void bar(const char *title) {
    button(8,8,62,36,T(back),BACK,PANEL,true);
    label(77,15,157,title,MINT,true);
}

static void form(void) {
    const char *title = page == SSID ? T(wifi) : page == PASSWORD ? T(password) :
                        page == CODE ? T(code) : T(engineer);
    line = label(7,6,225,title,MINT,true);
    entry = lv_textarea_create(lv_screen_active());
    lv_obj_set_pos(entry,7,32);
    lv_obj_set_size(entry,226,38);
    lv_obj_set_style_pad_all(entry,6,0);
    lv_textarea_set_one_line(entry,true);
    lv_textarea_set_max_length(entry,page == SSID ? 32 : page == PASSWORD ? 63 : page == CODE ? 6 : 95);
    if (page == PASSWORD || page == LOGIN || page == CODE) {
        lv_textarea_set_password_mode(entry,true);
        lv_textarea_set_password_show_time(entry,0);
    }
    if (page == CODE) lv_textarea_set_accepted_chars(entry,"0123456789");
    lv_obj_t *kb = lv_keyboard_create(lv_screen_active());
    lv_obj_set_size(kb,240,158);
    lv_obj_align(kb,LV_ALIGN_TOP_LEFT,0,74);
    lv_obj_set_style_text_font(kb,&lv_font_montserrat_14,LV_PART_ITEMS);
    lv_obj_set_style_pad_column(kb,2,0);
    lv_obj_set_style_pad_row(kb,3,0);
    if (page == CODE) lv_keyboard_set_mode(kb,LV_KEYBOARD_MODE_NUMBER);
    lv_keyboard_set_textarea(kb,entry);
    lv_obj_add_event_cb(kb,tap,LV_EVENT_READY,(void *)(uintptr_t)SUBMIT);
    lv_obj_add_event_cb(kb,tap,LV_EVENT_CANCEL,(void *)(uintptr_t)BACK);
    button(8,238,98,38,T(cancel),BACK,PANEL,true);
    button(112,238,120,38,page == SSID ? T(next) : T(apply),SUBMIT,BLUE,true);
}

static const char *message(void) {
    if (pending) return T(pending);
    if (s.completed && now_ms() - s.completed_at < 1700 && s.last != LOCK) {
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

static void draw(void) {
    dirty = false;
    rendered = page;
    last_draw = now_ms();
    lv_obj_clean(lv_screen_active());
    line = entry = NULL;
    char buf[64];
    const char *msg = message();
    if (page >= SSID && page <= LOGIN) { form(); return; }
    if (page == DASH) {
        bool paired = s.connection == PAIRED;
        label(12,15,132,paired && s.arm.simulated ? T(sim) : "ELBOT  /  S3", MINT,false);
        button(141,8,91,35,T(setup),SETUP,PANEL,true);
        if (!paired) {
            const int labels[] = {L_wifi,L_link,L_unpaired,L_sync};
            label(8,74,224,words[vi][labels[s.connection]],FG,true);
            label(8,103,224,"192.168.1.36 : 8787",MINT,true);
            label(6,134,228,T(trusted),WARN,true);
            label(4,165,232,msg ? msg : "",WARN,true);
            if (s.connection == UNPAIRED || s.connection == WIFI_SETUP)
                button(12,197,216,66,s.connection == UNPAIRED ? T(pair) : T(join),LINK,BLUE,true);
            return;
        }
        bool ok = enabled();
        const char *status = words[vi][conditions[fresh() ? s.arm.condition : LOST]];
        label(8,49,224,msg ? msg : status,ok ? MINT : WARN,true);
        if (s.arm.fault[0]) label(9,85,222,s.arm.fault,WARN,true);
        else pose(&s.arm,78);
        if (s.arm.condition == NEED_DRIVES)
            button(8,160,108,54,"M463",DIAG,BLUE,s.engineer && fresh());
        else button(8,160,108,54,T(jog),MOVE,BLUE,ok);
        button(122,160,110,54,T(teach),STORE,PANEL,ok);
        button(8,221,108,54,"I/O",BANK,PANEL,fresh());
        button(122,221,110,54,s.engineer ? T(lock) : T(unlock),AUTH,PANEL,fresh());
    } else if (page == SETTINGS || page == ERASE) {
        bar(T(setup));
        label(5,62,230,"192.168.1.36 : 8787",MINT,true);
        label(5,88,230,T(trusted),WARN,true);
        if (page == SETTINGS) {
            button(10,130,220,53,T(language),LANGUAGE,PANEL,true);
            button(10,196,220,53,T(forget),CLEAR,PANEL,true);
        } else {
            label(5,136,230,T(erase),FG,true);
            button(10,198,220,53,T(apply),ERASE_NOW,DANGER,true);
        }
    } else if (page == JOG_PAGE) {
        const char *groups[] = {T(xyz),T(rotate),"J1 - J3","J4 - J6"};
        button(8,7,55,38,T(back),BACK,PANEL,true);
        button(69,7,87,38,groups[group],GROUP,PANEL,true);
        snprintf(buf,sizeof buf,"%u %s",speed,group ? "°/s" : "mm/s");
        button(162,7,70,38,buf,FEED,PANEL,true);
        line = label(4,50,232,T(hold),MINT,true);
        for (int k = 0; k < 3; k++) {
            int y = 75 + 61*k, a = 3*group+k;
            snprintf(buf,sizeof buf,"%s  -",axis_names[a]);
            button(8,y,70,55,buf,MINUS+k,BLUE,enabled());
            snprintf(buf,sizeof buf,"%s  +",axis_names[a]);
            button(162,y,70,55,buf,PLUS+k,BLUE,enabled());
            axis_value[k] = label(80,y+16,80,axis_names[a],FG,true);
        }
        label(2,257,236,T(window),WARN,true);
    } else if (page == IO) {
        bar("T0  /  D1  •  OUT2");
        label(8,58,224,s.arm.mode == 1 ? "PNP  (+24 V)" : s.arm.mode == 2 ? "NPN  (0 V)" : T(mode),MINT,true);
        snprintf(buf,sizeof buf,"%s   %s",T(readback),s.arm.d1 < 0 ? "?" : s.arm.d1 ? T(on) : T(off));
        label(8,88,224,buf,FG,true);
        button(8,121,224,43,T(read),READ,PANEL,enabled());
        label(4,178,232,msg ? msg : T(warning),WARN,true);
        bool can = enabled() && s.arm.mode && s.arm.has_d1;
        button(8,211,108,58,T(off),OFF,PANEL,can && s.arm.d1 != 0);
        button(122,211,110,58,T(on),ON,BLUE,can && s.arm.d1 != 1);
    } else if (page == POINTS) {
        bar(T(teach));
        pose(&s.arm,65);
        label(4,161,232,msg ? msg : T(name),MINT,true);
        button(8,194,108,70,"P1",P1,BLUE,enabled());
        button(122,194,110,70,"P2",P2,BLUE,enabled());
    } else if (page == REVIEW) {
        bar(T(apply));
        if (reviewed.action == DIGITAL) {
            snprintf(buf,sizeof buf,"T0 / D1   %s    %s", reviewed.shown.mode == 1 ? "PNP" : "NPN",reviewed.on ? T(on) : T(off));
            label(5,73,230,buf,FG,true);
            label(5,112,230,T(warning),WARN,true);
        } else {
            snprintf(buf,sizeof buf,T(replace),reviewed.point == 1 ? "P1" : "P2");
            label(5,49,230,buf,WARN,true);
            pose(&reviewed.shown,79);
        }
        label(5,168,230,T(confirm),MINT,true);
        button(12,203,216,60,T(apply),OK,DANGER,enabled());
    }
}

static void update(void) {
    Status next = latest();
    bool changed = strcmp(s.arm.project,next.arm.project) || strcmp(s.arm.id,next.arm.id) ||
                   strcmp(s.arm.link,next.arm.link) || s.arm.simulated != next.arm.simulated;
    if (next.connection != s.connection || next.engineer != s.engineer || changed) {
        if (page != SETTINGS && page != ERASE) go(DASH);
    }
    if (pending && next.completed != waiting) {
        pending = false;
        if (page == REVIEW) go(DASH);
        dirty = true;
    }
    s = next;
    if (page == REVIEW && now_ms()-review_start > 10000) go(DASH);
    if (!pending && !enabled() && (page == JOG_PAGE || page == POINTS || page == REVIEW)) go(DASH);
    if (gesture && !boot_down()) atomic_store(&gesture, 0);
    if (page == JOG_PAGE && rendered == page && line) {
        const char *msg = message();
        const char *note = pending ? (gesture ? T(held) : T(pending)) :
            !boot_released ? T(release) : msg && s.result != SENT ? msg : T(hold);
        if (strcmp(lv_label_get_text(line),note)) lv_label_set_text(line,note);
        for (unsigned j = 0; j < 3; j++) {
            char number[20] = "";
            if (group < 2 && s.arm.position) snprintf(number,sizeof number,"%.1f",s.arm.pose[3*group+j]);
            else if (group >= 2 && s.arm.joints_known) snprintf(number,sizeof number,"%.1f",s.arm.joints[3*(group-2)+j]);
            else snprintf(number,sizeof number,"%s",axis_names[3*group+j]);
            if (strcmp(lv_label_get_text(axis_value[j]),number)) lv_label_set_text(axis_value[j],number);
        }
    }
    if (!finger && (dirty || ((page == DASH || page == POINTS || page == IO) && now_ms()-last_draw > 600))) draw();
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
    for (;;) {
        lv_timer_handler();
        update();
        sleep_ms(5);
    }
}
