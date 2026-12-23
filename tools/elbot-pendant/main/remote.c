#include "remote.h"
#include "board.h"
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include "esp_http_client.h"
#include "esp_wifi.h"
#include "esp_event.h"
#include "esp_netif.h"
#include "nvs_flash.h"
#include "freertos/queue.h"

#ifndef DX_ORIGIN
#define DX_ORIGIN "http://192.168.1.36:8787"
#endif
#define CAP 65536

// Only the network task owns credentials, the HTTP connection and machine state.
static atomic_bool linked, interrupted;
static QueueHandle_t jobs, status_queue, scans;
static char saved_ssid[33];
static bool join_failed;
static int64_t join_deadline, retry;
static Status state;
static nvs_handle_t store;
static char cookie[80], incoming[80], *payload;
static bool unauthorized, failed, refused;
static int64_t expires;
static const Intent *executing;
static JogReason jog_error;
static bool cancelled_before_write;
static esp_http_client_handle_t client;

static void wifi_event(void *ctx, esp_event_base_t base, int32_t event, void *data) {
    if (base == IP_EVENT && event == IP_EVENT_STA_GOT_IP) linked = true;
    if (base == WIFI_EVENT && event == WIFI_EVENT_STA_DISCONNECTED) {
        linked = false;
        interrupted = true;
    }
}

static esp_err_t header(esp_http_client_event_t *e) {
    if (e->event_id == HTTP_EVENT_ON_HEADER && !strcasecmp(e->header_key, "Set-Cookie")) {
        const char *value = e->header_value;
        if (strncmp(value, "dx_remote=", 10) == 0 && strspn(value + 10, "0123456789abcdefABCDEF") == 64 &&
            value[74] == ';') {
            memcpy(incoming, value, 74);
            incoming[74] = 0;
        }
    }
    return ESP_OK;
}

static void disconnect(void) {
    if (client) esp_http_client_cleanup(client);
    client = NULL;
}

// Manual HTTP transaction: no redirects, authentication retries or command replay.
static cJSON *post(const char *path, cJSON *data, int timeout, bool needs_contact, bool pulse, bool step) {
    char *body = cJSON_PrintUnformatted(data);
    cJSON_Delete(data);
    cJSON *result = NULL;
    incoming[0] = 0;
    refused = false;
    if (!body || !linked || interrupted) goto out;
    if (!client) {
        esp_http_client_config_t cfg = {
            .url=DX_ORIGIN, .event_handler=header, .disable_auto_redirect=true,
            .buffer_size=4096, .timeout_ms=timeout, .method=HTTP_METHOD_POST,
        };
        client = esp_http_client_init(&cfg);
    }
    if (!client || esp_http_client_set_url(client, path) != ESP_OK ||
        esp_http_client_set_method(client, HTTP_METHOD_POST) != ESP_OK ||
        esp_http_client_set_timeout_ms(client, timeout) != ESP_OK ||
        esp_http_client_set_header(client, "Content-Type", "application/json") != ESP_OK) goto out;
    if (*cookie && esp_http_client_set_header(client, "Cookie", cookie) != ESP_OK) goto out;
    int len = strlen(body);
    if (esp_http_client_open(client, len) != ESP_OK || !linked || interrupted) goto out;
    // Recheck after opening the socket. A blocked connect must not start a late move.
    if (needs_contact) {
        Contact c = current_contact();
        if (!executing || (step ? c.end != JOG_STEP : !held(executing,c,now_ms())) ||
            (!pulse && executing->action == JOG && now_ms()-executing->pressed > START_MS)) {
            jog_error = c.end ? c.end : pulse ? JOG_CANCEL : JOG_START_LATE;
            // The finger can lift while opening the request. Abandon its
            // incomplete headers, but keep the pairing and send stop as usual.
            cancelled_before_write = true;
            disconnect();
            explicit_bzero(body, len);
            cJSON_free(body);
            return NULL;
        }
    }
    if (esp_http_client_write(client, body, len) != len) goto out;
    int64_t size = esp_http_client_fetch_headers(client);
    int code = esp_http_client_get_status_code(client);
    if (code == 401) unauthorized = true;
    if (size <= 0 || size >= CAP) goto out;
    int n = esp_http_client_read_response(client, payload, size);
    if (n != size || !esp_http_client_is_complete_data_received(client)) goto out;
    payload[n] = 0;
    result = cJSON_ParseWithOpts(payload, NULL, true);
    if (code != 200) {
        refused = code>=400 && code<500 && code!=401 && cJSON_IsObject(result);
        if (executing && executing->action == JOG) {
            const char *err = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(result,"code"));
            jog_error = code == 401 || code == 403 ? JOG_DENIED :
                err && !strcmp(err,"outOfWorkspace") ? JOG_WORKSPACE :
                err && !strcmp(err,"busy") ? JOG_BUSY : JOG_REMOTE;
        }
        cJSON_Delete(result);
        result = NULL;
    }
out:
    if (body) { explicit_bzero(body, strlen(body)); cJSON_free(body); }
    if (!result && !refused) { failed = true; disconnect(); }
    return result;
}

static cJSON *call(const char *name, cJSON *args) {
    cJSON *data = cJSON_CreateObject();
    cJSON_AddStringToObject(data, "name", name);
    cJSON_AddItemToObject(data, "args", args);
    bool pulse = !strcmp(name,"jog_pulse");
    bool guarded = pulse || !strcmp(name,"jog_start") || !strcmp(name,PENDANT_STEP) ||
                   (!strcmp(name,"device_action") && executing) || !strcmp(name,"set_var") ||
                   !strcmp(name,PENDANT_RUN) || !strcmp(name,PENDANT_TEACH) || !strcmp(name,PENDANT_CONNECT) || !strcmp(name,PENDANT_DISCONNECT) ||
                   !strcmp(name,PENDANT_OUTPUT) || !strcmp(name,PENDANT_HOLD_MOTORS) ||
                   !strcmp(name,PENDANT_RELEASE) || !strcmp(name,"run_program") || !strcmp(name,"create_program");
    int64_t sent = now_ms();
    cJSON *reply = post(DX_ORIGIN "/api/call", data, jog_timeout(name), guarded, pulse, !strcmp(name,PENDANT_STEP));
    // Only pulse replies carry feedback. Never block a release on a separate poll.
    if (pulse && executing && jog_sample(reply,executing->gesture,sent,&state.sample))
        xQueueOverwrite(status_queue, &state);
    return reply;
}

static bool role(cJSON *data, const char *value) {
    const char *v = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(data, "role"));
    bool ok = v && !strcmp(v, value);
    cJSON_Delete(data);
    return ok;
}

static void remember(const char *value) {
    disconnect();
    strlcpy(cookie, value, sizeof cookie);
    if (*cookie) ESP_ERROR_CHECK(nvs_set_str(store, "pair", cookie));
    else (void)nvs_erase_key(store, "pair");
    ESP_ERROR_CHECK(nvs_commit(store));
}

static void reset_session(void) {
    state.engineer = false;
    state.pendant_jog = false;
    state.pendant_io = false;
    state.pendant_motors = false;
    state.pendant_teach = state.pendant_link = state.pendant_programs = false;
    state.updated = 0;
    state.arm = (Arm){0};
    if (linked) state.connection = *cookie ? SYNC : UNPAIRED;
    else if (join_failed) state.connection = JOIN_FAILED;
    else state.connection = *saved_ssid ? CONNECTING : WIFI_SETUP;
    disconnect();
}

// Scanning runs only on the network worker between requests. The display stays responsive.
static Outcome scan_wifi(void) {
    Networks found = {0};
    xQueueOverwrite(scans, &found);
    if (state.engineer) {
        cJSON_Delete(call("access_lock", cJSON_CreateObject()));
        reset_session();
    }
    if (!linked && state.connection == CONNECTING) {
        esp_wifi_disconnect();
        retry = now_ms() + 5000;
    }
    if (esp_wifi_scan_start(NULL, true) != ESP_OK) return REFUSED;
    uint16_t count = 0;
    if (esp_wifi_scan_get_ap_num(&count) != ESP_OK) {
        esp_wifi_clear_ap_list();
        return REFUSED;
    }
    // The driver returns strongest first. Keep one row per personal network.
    while (count-- && found.count < AP_LIMIT) {
        wifi_ap_record_t ap;
        if (esp_wifi_scan_get_ap_record(&ap) != ESP_OK) break;
        if (ap.authmode != WIFI_AUTH_WPA2_PSK && ap.authmode != WIFI_AUTH_WPA_WPA2_PSK &&
            ap.authmode != WIFI_AUTH_WPA3_PSK && ap.authmode != WIFI_AUTH_WPA2_WPA3_PSK) continue;
        ap.ssid[32] = 0;
        const char *name = (const char *)ap.ssid;
        if (!*name || strpbrk(name, "\r\n\t")) continue;
        unsigned i = 0;
        while (i < found.count && strcmp(found.items[i].ssid, name)) i++;
        if (i != found.count) continue;
        AccessPoint *row = &found.items[found.count++];
        strlcpy(row->ssid, name, sizeof row->ssid);
        row->rssi = ap.rssi;
    }
    esp_wifi_clear_ap_list();
    xQueueOverwrite(scans, &found);
    puts(found.count ? "DX_WIFI_SCAN_OK_NETWORKS" : "DX_WIFI_SCAN_OK_EMPTY");
    return SENT;
}

void scan_results(Networks *result) {
    if (!xQueuePeek(scans, result, 0)) result->count = 0;
}

static Outcome join(const Job *j) {
    if (!j->ssid[0] || strlen(j->secret) < 8 || strlen(j->secret) > 63) return REFUSED;
    // A pairing cookie belongs to a trusted network. Never send it on a new SSID.
    if (*cookie && strcmp(saved_ssid, j->ssid)) {
        if (linked) cJSON_Delete(post(DX_ORIGIN "/api/forget", cJSON_CreateObject(), 1200, false, false, false));
        remember("");
        failed = unauthorized = false;
    }
    esp_wifi_disconnect();
    linked = false;
    reset_session();
    wifi_config_t cfg = {0};
    memcpy(cfg.sta.ssid, j->ssid, strlen(j->ssid));
    memcpy(cfg.sta.password, j->secret, strlen(j->secret));
    cfg.sta.threshold.authmode = WIFI_AUTH_WPA2_PSK;
    cfg.sta.pmf_cfg.capable = true;
    cfg.sta.sae_pwe_h2e = WPA3_SAE_PWE_BOTH;
    esp_err_t result = esp_wifi_set_config(WIFI_IF_STA, &cfg);
    explicit_bzero(&cfg, sizeof cfg);
    if (result != ESP_OK) {
        join_failed = true;
        reset_session();
        return REFUSED;
    }
    strlcpy(saved_ssid, j->ssid, sizeof saved_ssid);
    join_failed = false;
    join_deadline = now_ms() + 15000;
    retry = 0;
    state.connection = CONNECTING;
    return SENT;
}

static Outcome handle(Job *j) {
    if (j->kind == SCAN) return scan_wifi();
    if (j->kind == SET_WIFI) return join(j);
    if (!linked || interrupted) return CANCELLED;
    if (j->kind == PAIR && state.connection == UNPAIRED) {
        cJSON *args = cJSON_CreateObject();
        cJSON_AddStringToObject(args,"name","Elbot Touch 1.83");
        cJSON_AddStringToObject(args,"code",j->secret);
        if (!role(post(DX_ORIGIN "/api/pair", args, 2800, false, false, false), "operator") || !incoming[0]) return REFUSED;
        remember(incoming);
        reset_session();
        return SENT;
    }
    if (state.connection != PAIRED) return CANCELLED;
    if (j->kind == UNLOCK && !state.engineer) {
        cJSON *args = cJSON_CreateObject();
        cJSON_AddStringToObject(args, "password", j->secret);
        state.engineer = role(call("access_unlock", args), "engineer");
        expires = now_ms() + 120000;
        return state.engineer ? SENT : REFUSED;
    }
    if (j->kind == LOCK) {
        reset_session();
        return SENT;
    }
    if (!same_arm(&state.arm,&j->intent.shown)) return CANCELLED;
    if (j->kind == STOP_JOBS) {
        if (!*j->intent.program.id || !state.arm.running) return REFUSED;
        bool direct=state.pendant_programs;
        if (!direct && (!state.engineer || now_ms()>=expires)) return REFUSED;
        cJSON *a=cJSON_CreateObject();
        cJSON_AddStringToObject(a,direct?"program":"id",j->intent.program.id);
        if (direct) cJSON_AddStringToObject(a,"project",state.arm.project);
        cJSON *reply=call(direct?PENDANT_FINISH:"finish_program",a);
        bool ok=cJSON_IsNull(reply);
        cJSON_Delete(reply);
        return ok ? SENT : UNCERTAIN;
    }
    if (j->kind == PROGRAMS)
        return program_at(call,j->intent.point,&state.program,&state.program_count,&state.program_running) ? SENT : REFUSED;
    if (j->kind == LOGS) {
        memset(state.log,0,sizeof state.log);
        cJSON *a=cJSON_CreateObject(), *q=cJSON_AddObjectToObject(a,"query");
        cJSON_AddStringToObject(q,"device",state.arm.id);
        cJSON_AddNumberToObject(q,"limit",6);
        cJSON *page=call("log_query",a);
        cJSON *lines=cJSON_GetObjectItemCaseSensitive(page,"lines");
        int n=cJSON_GetArraySize(lines);
        for(int i=0;i<n && i<6;i++) {
            cJSON *line=cJSON_GetArrayItem(lines,n-1-i);
            const char *dir=cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(line,"dir"));
            const char *text=cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(line,"text"));
            if (dir && text) snprintf(state.log[i],sizeof state.log[i],"%.6s  %.57s",dir,text);
        }
        cJSON_Delete(page);
        return n ? SENT : REFUSED;
    }
    // Remote accepts Home for paired Operators. Motor power and saving a
    // new home are separate operations and do not share this permission.
    bool direct_home = j->kind == OPERATE && j->intent.action == GO_HOME;
    bool direct_jog = state.pendant_jog && j->kind == OPERATE && j->intent.action == JOG;
    bool direct_io = state.pendant_io && !state.engineer &&
                     (j->kind==MODE || (j->kind==OPERATE && j->intent.action==DIGITAL));
    bool direct_motor = state.pendant_motors && !state.engineer && j->kind==OPERATE &&
                        (j->intent.action==POWER_ON || j->intent.action==POWER_OFF);
    j->intent.direct_hold=direct_motor && j->intent.action==POWER_ON;
    bool link_action = j->kind==OPERATE && (j->intent.action==ARM_CONNECT || j->intent.action==ARM_DISCONNECT);
    if (link_action && !state.pendant_link) return REFUSED;
    j->intent.direct_teach=state.pendant_teach && !state.engineer && j->kind==OPERATE && j->intent.action==TEACH;
    j->intent.direct_io=direct_io;
    bool program_action=state.pendant_programs &&
        (j->kind==DRY_CHECK || (j->kind==OPERATE && j->intent.action==RUN_JOB));
    j->intent.direct_run=program_action;
    bool direct=direct_home || direct_jog || direct_io || direct_motor || link_action ||
                j->intent.direct_teach || program_action;
    if ((!direct && (!state.engineer || now_ms() >= expires)) ||
        !state.updated || now_ms()-state.updated > STALE_MS) return CANCELLED;
    if (j->kind==READ_POINTS) return grid_points(call,&state.grid) ? SENT : REFUSED;
    if (j->kind==DRY_CHECK && *j->intent.program.id) {
        if (program_action) {
            cJSON *report=call(PENDANT_DRY,program_args(&state.arm,&j->intent.program));
            bool passed=cJSON_IsTrue(report);
            cJSON_Delete(report);
            return passed ? SENT : REFUSED;
        }
        cJSON *a=cJSON_CreateObject(), *q=cJSON_AddObjectToObject(a,"request");
        cJSON_AddStringToObject(q,"device",state.arm.id);
        cJSON_AddStringToObject(q,"program",j->intent.program.id);
        cJSON_AddBoolToObject(q,"path",false);
        cJSON *report=call("dry_run",a);
        const char *verdict=cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(report,"verdict"));
        bool ok=verdict && !strcmp(verdict,"completed") &&
            !cJSON_GetArraySize(cJSON_GetObjectItemCaseSensitive(report,"collisions")) &&
            !cJSON_GetArraySize(cJSON_GetObjectItemCaseSensitive(report,"problems"));
        cJSON_Delete(report);
        return ok ? SENT : REFUSED;
    }
    if (j->kind==INPUTS && state.arm.condition==READY) {
        cJSON *a=cJSON_CreateObject();
        cJSON_AddStringToObject(a,"device",state.arm.id);
        cJSON_AddStringToObject(cJSON_AddObjectToObject(a,"action"),"type","readInputs");
        cJSON *report=call("device_action",a);
        bool ok=cJSON_IsObject(report);
        cJSON *records=cJSON_GetObjectItemCaseSensitive(report,"commands"), *entry;
        ok &= cJSON_GetArraySize(records)>0;
        cJSON_ArrayForEach(entry,records) {
            const char *status=cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(entry,"state"));
            ok &= status && !strcmp(status,"done");
        }
        cJSON_Delete(report);
        return ok ? SENT : REFUSED;
    }
    bool drives = j->kind == DRIVES && state.arm.condition == NEED_DRIVES;
    if (drives || (j->kind == MODE && state.arm.condition == READY)) {
        cJSON *args = cJSON_CreateObject();
        cJSON_AddStringToObject(args, "device", state.arm.id);
        if (!direct_io) cJSON_AddStringToObject(args, "text", drives ? "M463" : "M12");
        cJSON *read = call(direct_io ? PENDANT_READ_MODE : "send_command_wait", args);
        cJSON *line = cJSON_GetArrayItem(cJSON_GetObjectItemCaseSensitive(read, "replies"), 0);
        const char *s = cJSON_GetStringValue(line);
        bool known = s && (drives ? !strncmp(s, "MotorState:", 11) :
            (!strcmp(s, "DO MODE:1,1,1,1,1,1,1,1") || !strcmp(s, "DO MODE:2,2,2,2,2,2,2,2")));
        cJSON_Delete(read);
        return known ? SENT : REFUSED;
    }
    if (j->kind != OPERATE || !permitted(j->intent.action,&state.arm) ||
        (j->intent.action==POWER_OFF && !state.pendant_jog)) return REFUSED;
    executing = &j->intent;
    JogReason reason = JOG_NONE;
    jog_error = JOG_NONE;
    cancelled_before_write = false;
    Outcome result = perform(&j->intent, call, now_ms, current_contact, sleep_ms, &reason);
    if (j->intent.action == JOG) {
        if (reason != JOG_STOP_UNKNOWN) {
            if (cancelled_before_write && !failed && linked && !interrupted)
                result = CANCELLED;
            if (jog_error) reason = jog_error;
            else if (!linked || interrupted || (failed && reason == JOG_NOT_READY))
                reason = JOG_NETWORK;
        }
        state.jog_reason = reason;
    }
    executing = NULL;
    if (j->intent.action!=JOG && cancelled_before_write && !failed) result=CANCELLED;
    if (refused && !failed && result==UNCERTAIN && reason!=JOG_STOP_UNKNOWN) result=REFUSED;
    if (result == SENT && state.engineer) expires = now_ms() + 120000;
    if (result == UNCERTAIN) reset_session();
    return result;
}

static void network(void *ignored) {
    ESP_ERROR_CHECK(nvs_open("dx_pendant", NVS_READWRITE, &store));
    size_t n = sizeof cookie;
    if (nvs_get_str(store, "pair", cookie, &n) != ESP_OK || strlen(cookie) != 74) cookie[0] = 0;
    payload = heap_caps_malloc(CAP, MALLOC_CAP_SPIRAM);
    if (!payload) abort();
    wifi_config_t wifi = {0};
    ESP_ERROR_CHECK(esp_wifi_get_config(WIFI_IF_STA, &wifi));
    if (wifi.sta.ssid[0]) {
        memcpy(saved_ssid, wifi.sta.ssid, 32);
        state.connection = CONNECTING;
        join_deadline = now_ms() + 15000;
    }
    explicit_bzero(&wifi, sizeof wifi);
    state.initialized = true;
    xQueueOverwrite(status_queue, &state);
    int64_t next = 0;
    Job job;
    for (;;) {
        bool have = xQueueReceive(jobs, &job, pdMS_TO_TICKS(25));
        if (atomic_exchange(&interrupted, false) || (state.engineer && now_ms() >= expires)) reset_session();
        if (have) {
            state.last = job.kind;
            if (job.kind == FORGET) {
                if (linked && *cookie) cJSON_Delete(post(DX_ORIGIN "/api/forget", cJSON_CreateObject(), 1200, false, false, false));
                remember("");
                esp_wifi_disconnect();
                esp_wifi_restore();
                esp_restart();
            }
            state.jog_reason = JOG_NONE;
            state.sample = (JogSample){0};
            if (job.kind == OPERATE && job.intent.action == JOG) {
                state.jog_reason = !linked || interrupted ? JOG_NETWORK :
                    !state.updated || now_ms()-state.updated > STALE_MS ? JOG_STALE :
                    !state.engineer && !state.pendant_jog ? JOG_DENIED : JOG_NOT_READY;
            }
            state.result = handle(&job);
            explicit_bzero(&job, sizeof job);
            ++state.completed;
            state.completed_at = now_ms();
            next = 0;
        }
        if (!linked && join_deadline && now_ms() >= join_deadline) {
            join_failed = true;
            join_deadline = 0;
            esp_wifi_disconnect();
            reset_session();
        }
        if (!linked && state.connection == CONNECTING && now_ms() >= retry) {
            esp_wifi_connect();
            retry = now_ms() + 5000;
        }
        if (linked && (state.connection == CONNECTING || state.connection == JOIN_FAILED)) {
            join_failed = false;
            join_deadline = 0;
            reset_session();
        }
        if (linked && *cookie && now_ms() >= next && !failed) {
            if (state.connection == SYNC) {
                cJSON *access = call("access_lock", cJSON_CreateObject());
                bool grant = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(access, "pendantJog"));
                bool io = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(access, "pendantIo"));
                bool motors = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(access, "pendantMotors"));
                bool teach = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(access, "pendantTeach"));
                bool link = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(access, "pendantLink"));
                bool programs = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(access, "pendantPrograms"));
                // role() consumes the response. Older servers omit the grant.
                if (role(access, "operator")) {
                    state.pendant_jog = grant;
                    state.pendant_io = grant && io;
                    state.pendant_motors = grant && motors;
                    state.pendant_teach = grant && teach;
                    state.pendant_link = grant && link;
                    state.pendant_programs = grant && programs;
                    if (state.pendant_programs) puts("DX_PENDANT_PROGRAMS_GRANTED");
                    if (state.pendant_teach) puts("DX_PENDANT_TEACH_GRANTED");
                    if (state.pendant_link) puts("DX_PENDANT_LINK_GRANTED");
                    if (state.pendant_motors) puts("DX_PENDANT_MOTORS_GRANTED");
                    if (state.pendant_io) puts("DX_PENDANT_IO_GRANTED");
                    state.connection = PAIRED;
                    if (grant) puts("DX_PENDANT_JOG_GRANTED");
                }
            }
            if (state.connection == PAIRED) {
                state.arm = inspect(call);
                if (state.arm.condition == LOST) failed = true;
                else state.updated = now_ms();
            }
            next = now_ms() + REFRESH_MS;
        }
        if (failed || unauthorized || interrupted) {
            if (unauthorized) remember("");
            reset_session();
            failed = unauthorized = false;
            next = now_ms() + 1200;
        }
        xQueueOverwrite(status_queue, &state);
    }
}

Status latest(void) {
    Status s = {0};
    xQueuePeek(status_queue, &s, 0);
    return s;
}

bool submit(Job *job) {
    bool ok = xQueueSend(jobs, job, 0);
    explicit_bzero(job, sizeof *job);
    return ok;
}

void network_init(void) {
    scans = xQueueCreate(1, sizeof(Networks));
    jobs = xQueueCreate(1, sizeof(Job));
    status_queue = xQueueCreate(1, sizeof(Status));
    ESP_ERROR_CHECK(nvs_flash_init());
    ESP_ERROR_CHECK(esp_netif_init());
    ESP_ERROR_CHECK(esp_event_loop_create_default());
    esp_netif_create_default_wifi_sta();
    wifi_init_config_t cfg = WIFI_INIT_CONFIG_DEFAULT();
    ESP_ERROR_CHECK(esp_wifi_init(&cfg));
    ESP_ERROR_CHECK(esp_event_handler_register(WIFI_EVENT, WIFI_EVENT_STA_DISCONNECTED, wifi_event, NULL));
    ESP_ERROR_CHECK(esp_event_handler_register(IP_EVENT, IP_EVENT_STA_GOT_IP, wifi_event, NULL));
    ESP_ERROR_CHECK(esp_wifi_set_mode(WIFI_MODE_STA));
    ESP_ERROR_CHECK(esp_wifi_start());
    ESP_ERROR_CHECK(esp_wifi_set_ps(WIFI_PS_NONE));
    if (xTaskCreate(network, "remote", 24576, NULL, 5, NULL) != pdPASS) abort();
}
