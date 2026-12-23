#include "remote.h"
#include "board.h"
#include <stdatomic.h>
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
static QueueHandle_t jobs, status_queue;
static Status state;
static nvs_handle_t store;
static char cookie[80], incoming[80], *payload;
static bool unauthorized, failed;
static int64_t expires;
static const Intent *executing;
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
            (!pulse && now_ms()-executing->pressed > START_MS)) goto out;
    }
    if (esp_http_client_write(client, body, len) != len) goto out;
    int64_t size = esp_http_client_fetch_headers(client);
    int code = esp_http_client_get_status_code(client);
    if (code == 401) unauthorized = true;
    if (size <= 0 || size >= CAP || code != 200) goto out;
    int n = esp_http_client_read_response(client, payload, size);
    if (n != size || !esp_http_client_is_complete_data_received(client)) goto out;
    payload[n] = 0;
    result = cJSON_ParseWithOpts(payload, NULL, true);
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
    return post(DX_ORIGIN "/api/call", data, !strncmp(name,"jog_",4) ? 170 : 1200, guarded, pulse);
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
    state.updated = 0;
    state.arm = (Arm){0};
    state.connection = !linked ? CONNECTING : *cookie ? SYNC : UNPAIRED;
    disconnect();
}

static Outcome handle(Job *j) {
    if (j->kind == SET_WIFI) {
        if (!j->ssid[0] || strlen(j->secret) < 8 || strlen(j->secret) > 63) return REFUSED;
        wifi_config_t cfg = {0};
        memcpy(cfg.sta.ssid, j->ssid, strlen(j->ssid));
        memcpy(cfg.sta.password, j->secret, strlen(j->secret));
        cfg.sta.threshold.authmode = WIFI_AUTH_WPA2_PSK;
        if (esp_wifi_set_config(WIFI_IF_STA, &cfg) != ESP_OK) return REFUSED;
        state.connection = CONNECTING;
        esp_wifi_connect();
        return SENT;
    }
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
    if (!state.engineer || now_ms() >= expires || now_ms()-state.updated > STALE_MS) return CANCELLED;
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
    Outcome result = perform(&j->intent, call, now_ms, current_contact, sleep_ms);
    executing = NULL;
    if (result == SENT) expires = now_ms() + 120000;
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
    if (wifi.sta.ssid[0]) state.connection = CONNECTING;
    explicit_bzero(&wifi, sizeof wifi);
    int64_t next = 0, retry = 0;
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
            state.result = handle(&job);
            explicit_bzero(&job, sizeof job);
            ++state.completed;
            state.completed_at = now_ms();
            next = 0;
        }
        if (!linked && state.connection != WIFI_SETUP && now_ms() >= retry) {
            esp_wifi_connect();
            retry = now_ms() + 5000;
        }
        if (linked && state.connection == CONNECTING) reset_session();
        if (linked && *cookie && now_ms() >= next && !failed) {
            if (state.connection == SYNC && role(call("access_lock", cJSON_CreateObject()), "operator"))
                state.connection = PAIRED;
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
