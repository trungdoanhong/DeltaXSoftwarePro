#include "control.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

#define field cJSON_GetObjectItemCaseSensitive
static const char *axes[] = {"x", "y", "z", "w", "u", "v"};

static const char *str(const cJSON *obj, const char *key) {
    const char *s = cJSON_GetStringValue(field(obj, key));
    return s ? s : "";
}
static bool eq(const cJSON *obj, const char *key, const char *value) {
    return strcmp(str(obj, key), value) == 0;
}
static bool copy(char *dst, size_t size, const char *s) {
    if (!*s || strlen(s) >= size) return false;
    strcpy(dst, s);
    return true;
}
static bool empty(const cJSON *a) {
    return cJSON_IsArray(a) && cJSON_GetArraySize(a) == 0;
}

static void pins(int8_t *values, int count, cJSON *list) {
    cJSON *pin;
    cJSON_ArrayForEach(pin,list) {
        double i = cJSON_GetNumberValue(field(pin,"index"));
        if (!cJSON_IsFalse(field(pin,"analog")) || !(i>=0 && i<count && i==floor(i))) continue;
        double v = cJSON_GetNumberValue(field(pin,"value"));
        values[(int)i] = isfinite(v) ? v!=0 : -1;
    }
}

static void decode(Arm *arm, cJSON *cell, cJSON *devices) {
    cJSON *running=field(cell,"running");
    arm->running = cJSON_GetArraySize(running)>0;
    if (cJSON_GetArraySize(running)==1) {
        const char *id=cJSON_GetStringValue(cJSON_GetArrayItem(running,0));
        if (id) copy(arm->running_id,sizeof arm->running_id,id);
    }
    arm->condition = NO_ARM;
    cJSON *device = NULL, *d;
    cJSON_ArrayForEach(d, devices) {
        if (!eq(field(d, "config"), "profile", "elbot")) continue;
        if (device) return; // Never select by order, even if only one is connected.
        device = d;
    }
    if (!device) return;
    cJSON *cfg = field(device, "config"), *link = field(cfg, "link");
    if (!copy(arm->id, sizeof arm->id, str(cfg, "id"))) return;
    arm->simulated = eq(link, "type", "simulated");
    if (eq(link, "type", "serial")) {
        if (!copy(arm->link, sizeof arm->link, str(link, "port"))) return;
        double baud=cJSON_GetNumberValue(field(link,"baud"));
        if (!(baud>0 && baud<=UINT32_MAX && baud==floor(baud))) return;
        arm->baud=(uint32_t)baud;
    } else if (arm->simulated) {
        if (!copy(arm->link, sizeof arm->link, str(link, "model"))) return;
    } else return;
    arm->condition = NOT_CONNECTED;
    cJSON *q = field(device, "queue"), *r = field(field(device, "state"), "robot");
    if (!eq(device, "connection", "connected")) {
        arm->can_connect = eq(device,"connection","disconnected") && eq(cell,"mode","ready") &&
            empty(field(cell,"running")) && empty(field(cell,"quarantined")) &&
            cJSON_IsNull(field(cell,"fault")) && cJSON_IsFalse(field(q,"quarantined")) &&
            cJSON_GetNumberValue(field(q,"pending"))==0 && cJSON_IsNull(field(q,"inFlight"));
        return;
    }
    cJSON *drive = field(r, "drives"), *p = field(r, "position");
    arm->position = cJSON_IsTrue(field(r, "positionTrusted"));
    cJSON *joints = field(r, "joints");
    arm->joints_known = cJSON_IsArray(joints) && cJSON_GetArraySize(joints) == 6;
    for (int i = 0; i < 6; i++) {
        arm->joints[i] = cJSON_GetNumberValue(cJSON_GetArrayItem(joints, i));
        arm->joints_known &= isfinite(arm->joints[i]);
        arm->pose[i] = cJSON_GetNumberValue(field(p, axes[i]));
        arm->position &= isfinite(arm->pose[i]);
    }
    arm->mode = eq(r, "outputMode", "pnp") ? 1 : eq(r, "outputMode", "npn") ? 2 : 0;
    pins(arm->outputs,8,field(r,"outputs"));
    pins(arm->outputs+8,2,field(r,"flangeOutputs"));
    pins(arm->inputs,10,field(r,"inputs"));
    pins(arm->inputs+10,2,field(r,"flangeInputs"));
    arm->motors = cJSON_IsTrue(field(r,"motorsEnabled")) ? 1 :
                  cJSON_IsFalse(field(r,"motorsEnabled")) ? 0 : -1;
    arm->condition = DRIVE;
    snprintf(arm->fault, sizeof arm->fault, "%.44s", str(drive, "fault"));
    if (!cJSON_IsNull(field(drive, "fault")) || !cJSON_IsFalse(field(drive, "estopPressed")) ||
        !cJSON_IsFalse(field(drive, "motionStop")) || !cJSON_IsFalse(field(r, "stopped")) ||
        !cJSON_IsNull(field(cell, "fault")) ||
        !cJSON_IsFalse(field(q, "quarantined"))) return;
    bool valid = cJSON_GetArraySize(field(drive, "statusWords")) == 6;
    cJSON *word;
    cJSON_ArrayForEach(word, field(drive, "statusWords")) {
        if (!cJSON_IsNumber(word)) valid = false;
        else if (word->valueint & 8) return;
    }
    arm->condition = BUSY;
    if (!eq(cell, "mode", "ready") || !empty(field(cell, "running")) ||
        !empty(field(cell, "quarantined")) || !cJSON_IsFalse(field(r, "moving")) ||
        eq(r,"homed","homing") || cJSON_IsObject(field(r,"tracking")) ||
        cJSON_GetNumberValue(field(q, "pending")) != 0 || !cJSON_IsNull(field(q, "inFlight"))) return;
    if (arm->motors == 0) arm->condition = RELEASED;
    else if (!arm->position || !eq(r, "homed", "homed")) arm->condition = NEED_HOME;
    else arm->condition = valid ? READY : NEED_DRIVES;
}

Arm inspect(Call call) {
    Arm arm = {0};
    memset(arm.outputs,-2,sizeof arm.outputs);
    memset(arm.inputs,-2,sizeof arm.inputs);
    cJSON *project = call("project_info", cJSON_CreateObject());
    bool ok = copy(arm.project, sizeof arm.project, str(project, "path"));
    cJSON_Delete(project);
    if (!ok) return arm;
    cJSON *cell = call("cell_state", cJSON_CreateObject());
    if (!cell) return arm;
    cJSON *devices = call("list_devices", cJSON_CreateObject());
    if (cJSON_IsArray(devices)) decode(&arm, cell, devices);
    cJSON_Delete(devices);
    cJSON_Delete(cell);
    return arm;
}

bool held(const Intent *i, Contact c, int64_t now) {
    if (!i->gesture || c.gesture!=i->gesture || now<i->pressed) return false;
    if (i->action!=JOG) {
        // A completed touch remains valid only for this request. A new
        // contact or a lost sample revokes it before the HTTP body is sent.
        JogReason required=i->action==POWER_OFF ? RELEASE_CONFIRMED : TOUCH_CONFIRMED;
        return c.end==required && now-i->pressed<CONFIRM_MS;
    }
    return c.end == JOG_NONE && c.seen >= i->pressed && now >= c.seen &&
           now-c.seen <= CONTACT_MS && now-i->pressed < JOG_MAX_MS;
}

static bool valid_sample(const Intent *i, Contact c, Clock clock_ms, JogReason *reason) {
    int64_t t = clock_ms();
    if (held(i,c,t)) return true;
    if (t - i->pressed >= JOG_MAX_MS) *reason = JOG_LIMIT;
    else if (c.end == JOG_RELEASE && t - i->pressed < JOG_PRESS_MS) *reason = JOG_TAP;
    else if (c.end) *reason = c.end;
    else if (t - c.seen > CONTACT_MS) *reason = JOG_SAMPLE_GAP;
    else *reason = JOG_CANCEL;
    return false;
}

static cJSON *lease_call(Call call, const char *name, double id) {
    cJSON *a = cJSON_CreateObject();
    cJSON_AddNumberToObject(a, "lease", id);
    if (!strcmp(name,"jog_pulse")) cJSON_AddBoolToObject(a,"readout",true);
    return call(name, a);
}

int jog_timeout(const char *name) {
    if (!strcmp(name,PENDANT_CONNECT) || !strcmp(name,PENDANT_DISCONNECT)) return 30000;
    if (!strcmp(name,PENDANT_TEACH)) return 3500;
    if (!strcmp(name,"dry_run") || !strcmp(name,PENDANT_DRY)) return 65000;
    if (!strcmp(name,PENDANT_RUN)) return 3500;
    if (!strcmp(name,"device_action") || !strcmp(name,PENDANT_OUTPUT) || !strcmp(name,PENDANT_HOLD_MOTORS)) return 30000;
    if (!strcmp(name,PENDANT_RELEASE)) return 3500;
    if (!strcmp(name,PENDANT_STEP)) return 3000;
    if (!strcmp(name,"jog_stop")) return STOP_TIMEOUT_MS;
    return !strncmp(name,"jog_",4) ? PULSE_TIMEOUT_MS : 1200;
}

bool jog_sample(const cJSON *reply, uint32_t gesture, int64_t sent, JogSample *out) {
    double age = cJSON_GetNumberValue(field(reply,"ageMs"));
    if (!isfinite(age) || age < 0 || age >= SAMPLE_MS) return false;
    const cJSON *p = field(reply,"position"), *joints = field(reply,"joints");
    JogSample sample = {.gesture=gesture, .sampled=sent-(int64_t)age,
                        .joints_known=cJSON_IsArray(joints) && cJSON_GetArraySize(joints)==6};
    for (int k = 0; k < 6; k++) {
        sample.pose[k] = cJSON_GetNumberValue(field(p,axes[k]));
        if (!isfinite(sample.pose[k])) return false;
        sample.joints[k] = cJSON_GetNumberValue(cJSON_GetArrayItem(joints,k));
        sample.joints_known &= isfinite(sample.joints[k]);
    }
    *out = sample;
    return true;
}

static bool same_pose(const Arm *a, const Arm *b) {
    for (int k = 0; k < 6; k++)
        if (!isfinite(a->pose[k]) || fabs(a->pose[k] - b->pose[k]) > 0.05) return false;
    return true;
}

bool same_arm(const Arm *a, const Arm *b) {
    return *a->id && *a->project && !strcmp(a->id,b->id) && !strcmp(a->project,b->project) &&
           a->simulated == b->simulated && a->baud == b->baud && !strcmp(a->link,b->link);
}

bool permitted(Action action, const Arm *a) {
    if (action==ARM_CONNECT) return a->condition==NOT_CONNECTED && a->can_connect;
    if (action==ARM_DISCONNECT) return !a->running && (a->condition==READY || a->condition==NEED_HOME ||
        a->condition==NEED_DRIVES || a->condition==RELEASED);
    if (action==POWER_OFF) return a->condition==READY && a->motors==1;
    if (action==POWER_ON) return a->condition==RELEASED;
    if (action==GO_HOME) return a->condition==READY || a->condition==NEED_HOME || a->condition==NEED_DRIVES;
    return a->condition==READY;
}

static void add_arm(cJSON *args,const Arm *arm) {
    cJSON_AddStringToObject(args,"device",arm->id);
    cJSON_AddStringToObject(args,"project",arm->project);
    cJSON *link=cJSON_AddObjectToObject(args,"link");
    cJSON_AddStringToObject(link,"type",arm->simulated?"simulated":"serial");
    cJSON_AddStringToObject(link,arm->simulated?"model":"port",arm->link);
    if (!arm->simulated) cJSON_AddNumberToObject(link,"baud",arm->baud);
}

cJSON *program_args(const Arm *arm, const Program *program) {
    cJSON *args=cJSON_CreateObject();
    add_arm(args,arm);
    cJSON_AddStringToObject(args,"program",program->id);
    cJSON_AddStringToObject(args,"title",program->name);
    cJSON_AddNumberToObject(args,"revision",program->revision);
    return args;
}

bool program_at(Call call, unsigned index, Program *program, unsigned *count, bool *running) {
    *program = (Program){0};
    *count = 0;
    *running = false;
    cJSON *list = call("list_programs",cJSON_CreateObject());
    if (!cJSON_IsArray(list)) { cJSON_Delete(list); return false; }
    *count = cJSON_GetArraySize(list);
    cJSON *m = cJSON_GetArrayItem(list,index);
    program->revision = cJSON_GetNumberValue(field(m,"revision"));
    bool ok = copy(program->id,sizeof program->id,str(m,"id")) &&
              copy(program->name,sizeof program->name,str(m,"name")) &&
              isfinite(program->revision) && program->revision <= 9007199254740991.0;
    cJSON_Delete(list);
    if (!ok) { *program=(Program){0}; return false; }
    cJSON *cell = call("cell_state",cJSON_CreateObject());
    cJSON *id;
    cJSON_ArrayForEach(id,field(cell,"running")) {
        if (cJSON_IsString(id) && !strcmp(id->valuestring,program->id)) *running = true;
    }
    ok = cJSON_IsArray(field(cell,"running"));
    cJSON_Delete(cell);
    return ok;
}

bool grid_points(Call call, Grid *grid) {
    for (int j=0; j<2; j++) {
        const char *key = j ? "P2":"P1";
        cJSON *a = cJSON_CreateObject();
        cJSON_AddStringToObject(a,"prefix",key);
        cJSON *list = call("list_vars",a), *entry;
        bool found=false;
        cJSON_ArrayForEach(entry,list) {
            if (!eq(entry,"name",key) || !eq(field(entry,"value"),"type","point3")) continue;
            cJSON *p = field(field(entry,"value"),"value");
            found=true;
            for (int k=0;k<6;k++) {
                double v = cJSON_GetNumberValue(field(p,axes[k]));
                found &= isfinite(v) && fabs(v)<10000;
                grid->points[j][k]=v;
            }
        }
        cJSON_Delete(list);
        if (!found) return false;
    }
    return true;
}

// Generate one finite, editable GScript. Freeze the two reviewed six-axis
// poses so re-teaching a point later cannot silently move this grid.
bool grid_source(const Grid *g, char *out, size_t size) {
    if (g->rows<1 || g->cols<1 || g->rows>10 || g->cols>10 ||
        g->dx < -200 || g->dx>200 || g->dy < -200 || g->dy>200 ||
        (g->cols>1 && !g->dx) || (g->rows>1 && !g->dy) ||
        g->lift<5 || g->lift>150 || g->pin<0 || g->pin>9 ||
        g->feed<1 || g->feed>20) return false;
    for (int p=0;p<2;p++) for (int k=0;k<6;k++)
        if (!isfinite(g->points[p][k]) || fabs(g->points[p][k])>=10000) return false;
    const double *a=g->points[0], *b=g->points[1];
    double high=fmax(a[2],b[2])+g->lift;
    int n=snprintf(out,size,
        "; Elbot | P1 pick, P2 place | Check approach and clearances in Dry run\n"
        "; T%d D%d active high. Start with an empty, open gripper.\n"
        "G90\nG01 Z%.3f F%d\n#PadRow = 0\nWHILE #PadRow < %d\n"
        "  #PadCol = 0\n  WHILE #PadCol < %d\n"
        "    G01 X%.3f Y%.3f Z%.3f W%.3f U%.3f V%.3f F%d\n"
        "    G01 Z%.3f\n    M03 D%d W1 T%d\n    G04 P300\n    G01 Z%.3f\n"
        "    G01 X[%.3f + #PadCol * %d] Y[%.3f + #PadRow * %d] Z%.3f W%.3f U%.3f V%.3f F%d\n"
        "    G01 Z%.3f\n    M03 D%d W0 T%d\n    G04 P300\n    G01 Z%.3f\n"
        "    #PadCol = #PadCol + 1\n  ENDWHILE\n  #PadRow = #PadRow + 1\nENDWHILE\n",
        g->pin/8,g->pin%8,high,g->feed,g->rows,g->cols,
        a[0],a[1],high,a[3],a[4],a[5],g->feed,
        a[2],g->pin%8,g->pin/8,high,
        b[0],g->dx,b[1],g->dy,high,b[3],b[4],b[5],g->feed,
        b[2],g->pin%8,g->pin/8,high);
    return n>0 && (size_t)n<size;
}

static bool same_program(Call call,const Intent *i) {
    unsigned count;
    bool running;
    Program p;
    return program_at(call,i->point,&p,&count,&running) && !running &&
        !strcmp(p.id,i->program.id) && !strcmp(p.name,i->program.name) && p.revision==i->program.revision;
}

static bool prepare_grid(Call call,const Intent *i,cJSON *args) {
    Grid g=i->grid;
    char source[1152],name[64];
    if (!grid_points(call,&g) || memcmp(i->grid.points,g.points,sizeof g.points) ||
        !grid_source(&g,source,sizeof source) || i->shown.outputs[g.pin]==-2 ||
        (g.pin<8 && !i->shown.mode)) return false;
    cJSON *check=cJSON_CreateObject();
    cJSON_AddStringToObject(check,"source",source);
    cJSON *report=call("gscript_validate",check);
    bool ok=cJSON_IsTrue(field(report,"ok"));
    cJSON_Delete(report);
    if (!ok) return false;
    snprintf(name,sizeof name,"Pick Place %dx%d",g.rows,g.cols);
    cJSON_AddStringToObject(args,"name",name);
    cJSON_AddStringToObject(args,"source",source);
    return true;
}

Outcome perform(const Intent *i, Call call, Clock clock_ms, Sample sample, void (*wait_ms)(int),
                JogReason *reason) {
    *reason = JOG_NOT_READY;
    if (!permitted(i->action,&i->shown)) return CANCELLED;
    bool step = false;
    if (i->action != JOG && !valid_sample(i, sample(), clock_ms, reason)) return CANCELLED;
    Arm now = inspect(call);
    if (!permitted(i->action,&now)) return REFUSED;
    *reason = JOG_CHANGED;
    if (!same_arm(&now,&i->shown) || now.condition!=i->shown.condition ||
        (i->shown.position && (!now.position || !same_pose(&i->shown,&now))))
        return REFUSED;
    // Only a clean short press followed by stable lift can request one step.
    // Once continuous motion starts its release never enters this branch again.
    while (i->action == JOG) {
        Contact c = sample();
        if (c.end == JOG_STEP) { step = true; break; }
        if (clock_ms()-i->pressed > START_MS) { *reason=JOG_START_LATE; return CANCELLED; }
        if (c.end != JOG_TAP_WAIT) {
            if (!valid_sample(i,c,clock_ms,reason)) return CANCELLED;
            if (clock_ms()-i->pressed >= JOG_PRESS_MS) break;
        }
        wait_ms(5);
    }
    if (!step && !valid_sample(i,sample(),clock_ms,reason)) return CANCELLED;
    if (clock_ms() - i->pressed > (i->action==JOG ? START_MS : CONFIRM_MS)) {
        *reason = JOG_START_LATE;
        return CANCELLED;
    }
    cJSON *args = cJSON_CreateObject();
    const char *op;
    if (i->action==ARM_CONNECT || i->action==ARM_DISCONNECT ||
        (i->action==TEACH && i->direct_teach && i->point>=1 && i->point<=16)) {
        add_arm(args,&now);
        if (i->action==TEACH) {
            op=PENDANT_TEACH;
            cJSON_AddNumberToObject(args,"point",i->point);
            cJSON_AddItemToObject(args,"shown",cJSON_CreateDoubleArray(i->shown.pose,6));
        } else op=i->action==ARM_CONNECT ? PENDANT_CONNECT : PENDANT_DISCONNECT;
    } else if (i->action == JOG && i->axis < 12 && (i->direction == 1 || i->direction == -1) &&
        (i->speed == 1 || i->speed == 2 || i->speed == 5 ||
         (i->axis < 3 && (i->speed == 10 || i->speed == 20)))) {
        op = step ? PENDANT_STEP : "jog_start";
        cJSON *req = cJSON_AddObjectToObject(args, "request");
        cJSON_AddStringToObject(req, "device", now.id);
        cJSON_AddStringToObject(req, "axis", i->axis < 6 ? axes[i->axis] : "x");
        cJSON_AddNumberToObject(req, "direction", i->direction);
        cJSON_AddNumberToObject(req, "feed", i->speed);
        if (i->axis >= 6) cJSON_AddNumberToObject(req, "joint", i->axis - 5);
        cJSON_AddBoolToObject(req, "toolFrame", false);
    } else if (i->action == DIGITAL && i->pin>=0 && i->pin<10 &&
               (i->pin>=8 || (now.mode && i->shown.mode==now.mode)) &&
               now.outputs[i->pin]!=-2 && i->shown.outputs[i->pin]==now.outputs[i->pin] &&
               now.outputs[i->pin]!=(int)i->on) {
        cJSON_AddStringToObject(args,"device",now.id);
        if (i->direct_io) {
            op=PENDANT_OUTPUT;
            cJSON_AddNumberToObject(args,"bank",i->pin/8);
            cJSON_AddNumberToObject(args,"index",i->pin%8);
            cJSON_AddNumberToObject(args,"previous",now.outputs[i->pin]);
            cJSON_AddBoolToObject(args,"on",i->on);
            if (i->pin<8) cJSON_AddStringToObject(args,"mode",now.mode==1 ? "pnp" : "npn");
        } else {
            op="device_action";
            cJSON *a=cJSON_AddObjectToObject(args,"action");
            cJSON_AddNumberToObject(a,"index",i->pin%8);
            if (i->pin<8) {
                cJSON_AddStringToObject(a,"type","setOutput");
                cJSON_AddBoolToObject(a,"analog",false);
                cJSON_AddNumberToObject(a,"value",i->on?1:0);
            } else {
                cJSON_AddStringToObject(a,"type","setFlangeOutput");
                cJSON_AddBoolToObject(a,"on",i->on);
            }
        }
    } else if (i->action==POWER_ON && i->direct_hold) {
        op=PENDANT_HOLD_MOTORS;
        cJSON_AddStringToObject(args,"device",now.id);
    } else if (i->action == GO_HOME || i->action == POWER_ON) {
        op="device_action";
        cJSON_AddStringToObject(args,"device",now.id);
        cJSON *a=cJSON_AddObjectToObject(args,"action");
        cJSON_AddStringToObject(a,"type",i->action==GO_HOME?"home":"setMotors");
        if (i->action==POWER_ON) cJSON_AddBoolToObject(a,"enabled",true);
    } else if (i->action==POWER_OFF && i->supported) {
        cJSON *review=cJSON_CreateObject();
        cJSON_AddStringToObject(review,"device",now.id);
        cJSON *nonce=call(PENDANT_REVIEW_RELEASE,review);
        if (!cJSON_IsString(nonce) || strlen(nonce->valuestring)!=48) {
            cJSON_Delete(nonce);
            cJSON_Delete(args);
            return REFUSED;
        }
        op=PENDANT_RELEASE;
        cJSON_AddItemToObject(args,"nonce",nonce);
        cJSON_AddStringToObject(args,"device",now.id);
        cJSON_AddBoolToObject(args,"confirmed",true);
        cJSON_AddBoolToObject(args,"supported",true);
    } else if (i->action == RUN_JOB && same_program(call,i)) {
        if (i->direct_run) {
            op=PENDANT_RUN;
            cJSON_Delete(args);
            args=program_args(&now,&i->program);
        } else {
            op="run_program";
            cJSON_AddStringToObject(args,"id",i->program.id);
            cJSON_AddStringToObject(cJSON_AddObjectToObject(args,"options"),"defaultDevice",now.id);
        }
    } else if (i->action == MAKE_GRID && now.mode==i->shown.mode && prepare_grid(call,i,args)) {
        op="create_program";
    } else if (i->action == TEACH && i->point>=1 && i->point<=16) {
        op = "set_var";
        char key[10];
        snprintf(key,sizeof key,"P%d",i->point);
        cJSON_AddStringToObject(args,"name",key);
        cJSON_AddBoolToObject(args, "persistent", true);
        cJSON *value = cJSON_AddObjectToObject(args, "value");
        cJSON_AddStringToObject(value, "type", "point3");
        cJSON *coords = cJSON_AddObjectToObject(value, "value");
        for (int k = 0; k < 6; k++) cJSON_AddNumberToObject(coords, axes[k], i->shown.pose[k]);
    } else {
        cJSON_Delete(args);
        return REFUSED;
    }
    // No retries. A lost response could mean that the request was already applied.
    if (step ? sample().end != JOG_STEP : !valid_sample(i,sample(),clock_ms,reason)) {
        cJSON_Delete(args);
        return CANCELLED;
    }
    int64_t sent_at = clock_ms();
    *reason = JOG_START_UNKNOWN;
    cJSON *response = call(op, args);
    if (!response) return UNCERTAIN;
    if (step) {
        bool done = cJSON_IsTrue(response);
        cJSON_Delete(response);
        if (done) *reason = JOG_STEP_DONE;
        return done ? SENT : UNCERTAIN;
    }
    if (i->action != JOG) {
        bool ack = cJSON_IsNull(response);
        if (i->action==ARM_CONNECT || i->action==ARM_DISCONNECT) ack=cJSON_IsTrue(response);
        else if (i->action == POWER_OFF) ack=eq(response,"device",now.id) && eq(response,"state","done") && eq(response,"text","M84");
        else if (i->action == RUN_JOB) ack=eq(response,"program",i->program.id);
        else if (i->action == MAKE_GRID) ack=*str(response,"id")!=0;
        else if (i->action == DIGITAL || i->action==GO_HOME || i->action==POWER_ON) {
            cJSON *result = field(response, "device"), *records = field(response, "commands");
            ack = eq(field(result,"config"),"id",now.id) && cJSON_GetArraySize(records)>0;
            cJSON *record;
            cJSON_ArrayForEach(record,records)
                ack &= eq(record,"state","done") && eq(record,"device",now.id);
        }
        cJSON_Delete(response);
        return ack ? SENT : UNCERTAIN;
    }
    double id = cJSON_GetNumberValue(field(response, "id"));
    bool valid = eq(response, "device", now.id) && id >= 1 && id <= 9007199254740991.0 && floor(id) == id;
    double beat = cJSON_GetNumberValue(field(response, "heartbeatMs"));
    double max_ms = cJSON_GetNumberValue(field(response, "maxMs"));
    cJSON_Delete(response);
    if (!valid) return UNCERTAIN;
    bool ok = beat >= 250 && beat <= 500 && isfinite(max_ms) && max_ms > 0;
    if (clock_ms() - sent_at > PULSE_TIMEOUT_MS) {
        *reason = JOG_START_LATE;
        ok = false;
    }
    // The first heartbeat deadline starts when the request goes on the wire,
    // not while inspecting the pose before a lease exists.
    int64_t last = sent_at;
    while (ok && valid_sample(i,sample(),clock_ms,reason)) {
        int64_t t = clock_ms();
        if (t - i->pressed >= max_ms) { *reason = JOG_LIMIT; break; }
        if (t - last > 185) { *reason = JOG_PULSE_LATE; ok = false; break; }
        if (t - last >= 100) {
            last = t;
            cJSON *reply = lease_call(call, "jog_pulse", id);
            ok = cJSON_IsNull(reply) || (cJSON_IsObject(reply) &&
                cJSON_IsNumber(field(reply,"ageMs")) && cJSON_IsObject(field(reply,"position")));
            if (!ok) *reason = JOG_PULSE_LOST;
            cJSON_Delete(reply);
        }
        if (ok) wait_ms(5);
    }
    // A release during jog_start must also end the lease. Never issue a global STOP.
    cJSON *stopped = lease_call(call, "jog_stop", id);
    if (!cJSON_IsNull(stopped)) {
        *reason = JOG_STOP_UNKNOWN;
        ok = false;
    }
    cJSON_Delete(stopped);
    return ok ? SENT : UNCERTAIN;
}
