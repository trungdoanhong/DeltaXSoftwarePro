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

static void decode(Arm *arm, cJSON *cell, cJSON *devices) {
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
    } else if (arm->simulated) {
        if (!copy(arm->link, sizeof arm->link, str(link, "model"))) return;
    } else return;
    arm->condition = NOT_CONNECTED;
    if (!eq(device, "connection", "connected")) return;
    cJSON *q = field(device, "queue"), *r = field(field(device, "state"), "robot");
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
    cJSON *pin;
    cJSON_ArrayForEach(pin, field(r, "outputs")) {
        if (cJSON_IsFalse(field(pin, "analog")) && cJSON_GetNumberValue(field(pin, "index")) == 1) {
            arm->has_d1 = true;
            if (cJSON_IsNumber(field(pin, "value"))) arm->d1 = !!cJSON_GetNumberValue(field(pin, "value"));
        }
    }
    arm->condition = DRIVE;
    snprintf(arm->fault, sizeof arm->fault, "%.44s", str(drive, "fault"));
    if (!cJSON_IsNull(field(drive, "fault")) || !cJSON_IsFalse(field(drive, "estopPressed")) ||
        !cJSON_IsFalse(field(drive, "motionStop")) || !cJSON_IsFalse(field(r, "stopped")) ||
        cJSON_IsFalse(field(r, "motorsEnabled")) || !cJSON_IsNull(field(cell, "fault")) ||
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
        cJSON_GetNumberValue(field(q, "pending")) != 0 || !cJSON_IsNull(field(q, "inFlight"))) return;
    if (!arm->position || !eq(r, "homed", "homed")) arm->condition = NEED_HOME;
    else arm->condition = valid ? READY : NEED_DRIVES;
}

Arm inspect(Call call) {
    Arm arm = {.d1 = -1};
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
    const int limit = i->action == JOG ? JOG_MAX_MS : CONFIRM_MS;
    return (i->action == JOG || c.boot) && c.end == JOG_NONE && c.gesture == i->gesture && c.gesture != 0 && c.seen >= i->pressed &&
        now >= c.seen && now - c.seen <= CONTACT_MS && now - i->pressed < limit;
}

static bool contact_valid(const Intent *i, Sample sample, Clock clock_ms, JogReason *reason) {
    Contact c = sample();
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

Outcome perform(const Intent *i, Call call, Clock clock_ms, Sample sample, void (*wait_ms)(int),
                JogReason *reason) {
    *reason = JOG_NOT_READY;
    if (i->shown.condition != READY || !contact_valid(i, sample, clock_ms, reason)) return CANCELLED;
    Arm now = inspect(call);
    if (now.condition != READY) return REFUSED;
    *reason = JOG_CHANGED;
    if (strcmp(now.project, i->shown.project) || strcmp(now.id, i->shown.id) ||
        now.simulated != i->shown.simulated || strcmp(now.link, i->shown.link) || !same_pose(&i->shown, &now))
        return REFUSED;
    // A single tap or a contact that ended during preflight must not start motion.
    while (i->action == JOG && clock_ms() - i->pressed < JOG_PRESS_MS) {
        if (!contact_valid(i,sample,clock_ms,reason)) return CANCELLED;
        wait_ms(5);
    }
    if (!contact_valid(i,sample,clock_ms,reason)) return CANCELLED;
    if (clock_ms() - i->pressed > START_MS) {
        *reason = JOG_START_LATE;
        return CANCELLED;
    }
    cJSON *args = cJSON_CreateObject();
    const char *op;
    if (i->action == JOG && i->axis < 12 && (i->direction == 1 || i->direction == -1) &&
        (i->speed == 1 || i->speed == 2 || i->speed == 5 ||
         (i->axis < 3 && (i->speed == 10 || i->speed == 20)))) {
        op = "jog_start";
        cJSON *req = cJSON_AddObjectToObject(args, "request");
        cJSON_AddStringToObject(req, "device", now.id);
        cJSON_AddStringToObject(req, "axis", i->axis < 6 ? axes[i->axis] : "x");
        cJSON_AddNumberToObject(req, "direction", i->direction);
        cJSON_AddNumberToObject(req, "feed", i->speed);
        if (i->axis >= 6) cJSON_AddNumberToObject(req, "joint", i->axis - 5);
        cJSON_AddBoolToObject(req, "toolFrame", false);
    } else if (i->action == DIGITAL && now.has_d1 && now.mode && i->shown.mode == now.mode &&
               i->shown.d1 == now.d1 && now.d1 != (int)i->on) {
        op = "device_action";
        cJSON_AddStringToObject(args, "device", now.id);
        cJSON *a = cJSON_AddObjectToObject(args, "action");
        cJSON_AddStringToObject(a, "type", "setOutput");
        cJSON_AddNumberToObject(a, "index", 1);
        cJSON_AddBoolToObject(a, "analog", false);
        cJSON_AddNumberToObject(a, "value", i->on ? 1 : 0);
    } else if (i->action == TEACH && (i->point == 1 || i->point == 2)) {
        op = "set_var";
        cJSON_AddStringToObject(args, "name", i->point == 1 ? "P1" : "P2");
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
    if (!contact_valid(i,sample,clock_ms,reason)) { cJSON_Delete(args); return CANCELLED; }
    int64_t sent_at = clock_ms();
    *reason = JOG_START_UNKNOWN;
    cJSON *response = call(op, args);
    if (!response) return UNCERTAIN;
    if (i->action != JOG) {
        bool ack = cJSON_IsNull(response);
        if (i->action == DIGITAL) {
            cJSON *result = field(response, "device"), *records = field(response, "commands");
            cJSON *record = cJSON_GetArrayItem(records, 0);
            ack = eq(field(result, "config"), "id", now.id) && cJSON_GetArraySize(records) == 1 &&
                eq(record, "state", "done") && eq(record, "device", now.id);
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
    if (clock_ms() - i->pressed > START_MS) {
        *reason = JOG_START_LATE;
        ok = false;
    }
    // The first heartbeat deadline starts when the request goes on the wire,
    // not while inspecting the pose before a lease exists.
    int64_t last = sent_at;
    while (ok && contact_valid(i,sample,clock_ms,reason)) {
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
