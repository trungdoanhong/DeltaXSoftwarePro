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
static bool unauthorized, failed;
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
static cJSON *post(const char *path, cJSON *data, int timeout, bool needs_contact, bool pulse) {
    char *body = cJSON_PrintUnformatted(data);
    cJSON_Delete(data);
    cJSON *result = NULL;
    incoming[0] = 0;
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
        if (!executing || !held(executing,c,now_ms()) ||
            (!pulse && now_ms()-executing->pressed > START_MS)) {
            jog_error = c.end ? c.end : pulse ? JOG_CANCEL : JOG_START_LATE;
            // The finger can lift while opening the request. Abandon its
            // incomplete headers, but keep the pairing and send stop as usual.
            if (executing && executing->action == JOG) {
                cancelled_before_write = true;
                disconnect();
                explicit_bzero(body, len);
                cJSON_free(body);
                return NULL;
            }
            goto out;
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
    if (!result) { failed = true; disconnect(); }
    return result;
}

static cJSON *call(const char *name, cJSON *args) {
    cJSON *data = cJSON_CreateObject();
    cJSON_AddStringToObject(data, "name", name);
    cJSON_AddItemToObject(data, "args", args);
    bool pulse = !strcmp(name,"jog_pulse");
    bool guarded = pulse || !strcmp(name,"jog_start") || !strcmp(name,"device_action") || !strcmp(name,"set_var");
    int64_t sent = now_ms();
    cJSON *reply = post(DX_ORIGIN "/api/call", data, jog_timeout(name), guarded, pulse);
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
        if (linked) cJSON_Delete(post(DX_ORIGIN "/api/forget", cJSON_CreateObject(), 1200, false, false));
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
        if (!role(post(DX_ORIGIN "/api/pair", args, 2800, false, false), "operator") || !incoming[0]) return REFUSED;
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
    bool direct_jog = state.pendant_jog && j->kind == OPERATE && j->intent.action == JOG;
    if ((!direct_jog && (!state.engineer || now_ms() >= expires)) ||
        !state.updated || now_ms()-state.updated > STALE_MS) return CANCELLED;
    bool drives = j->kind == DRIVES && state.arm.condition == NEED_DRIVES;
    if ((drives || (j->kind == MODE && state.arm.condition == READY)) &&
        !strcmp(state.arm.id, j->intent.shown.id) &&
        !strcmp(state.arm.project, j->intent.shown.project) && !strcmp(state.arm.link, j->intent.shown.link)) {
        cJSON *args = cJSON_CreateObject();
        cJSON_AddStringToObject(args, "device", state.arm.id);
        cJSON_AddStringToObject(args, "text", drives ? "M463" : "M12");
        cJSON *read = call("send_command_wait", args);
        cJSON *line = cJSON_GetArrayItem(cJSON_GetObjectItemCaseSensitive(read, "replies"), 0);
        const char *s = cJSON_GetStringValue(line);
        bool known = s && (drives ? !strncmp(s, "MotorState:", 11) :
            (!strcmp(s, "DO MODE:1,1,1,1,1,1,1,1") || !strcmp(s, "DO MODE:2,2,2,2,2,2,2,2")));
        cJSON_Delete(read);
        return known ? SENT : REFUSED;
    }
    if (j->kind != OPERATE || state.arm.condition != READY) return REFUSED;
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
                if (linked && *cookie) cJSON_Delete(post(DX_ORIGIN "/api/forget", cJSON_CreateObject(), 1200, false, false));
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
                // role() consumes the response. Older servers omit the grant.
                if (role(access, "operator")) {
                    state.pendant_jog = grant;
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
    if (xTaskCreate(network, "remote", 16384, NULL, 5, NULL) != pdPASS) abort();
}
