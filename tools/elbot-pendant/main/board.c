// Waveshare ESP32-S3-Touch-LCD-1.83, ST7789P + CST816D. No UART use.
#include "board.h"
#include "driver/gpio.h"
#include "driver/spi_master.h"
#include "driver/i2c_master.h"
#include "esp_timer.h"
#include "esp_lcd_panel_vendor.h"
#include "esp_lcd_panel_io.h"
#include "esp_lcd_panel_ops.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"

static esp_lcd_panel_handle_t lcd;
static i2c_master_dev_handle_t touch;
static SemaphoreHandle_t done;

int64_t now_ms(void) { return esp_timer_get_time() / 1000; }
static uint32_t tick(void) { return (uint32_t)now_ms(); }
void sleep_ms(int ms) { vTaskDelay(pdMS_TO_TICKS(ms)); }
bool boot_down(void) { return gpio_get_level(GPIO_NUM_0) == 0; }

static bool sent(esp_lcd_panel_io_handle_t io, esp_lcd_panel_io_event_data_t *event, void *ctx) {
    BaseType_t wake = pdFALSE;
    xSemaphoreGiveFromISR(done, &wake);
    return wake == pdTRUE;
}

static void flush(lv_display_t *display, const lv_area_t *a, uint8_t *pixels) {
    lv_draw_sw_rgb565_swap(pixels, lv_area_get_size(a));
    ESP_ERROR_CHECK(esp_lcd_panel_draw_bitmap(lcd, a->x1, a->y1, a->x2+1, a->y2+1, pixels));
    if (!xSemaphoreTake(done, pdMS_TO_TICKS(100))) abort();
    lv_display_flush_ready(display);
}

static void read_touch(lv_indev_t *dev, lv_indev_data_t *data) {
    uint8_t reg = 2, buf[5];
    bool ok = i2c_master_transmit_receive(touch, &reg, 1, buf, sizeof buf, 10) == ESP_OK;
    int x = ok ? ((buf[1] & 15) << 8) | buf[2] : -1;
    int y = ok ? ((buf[3] & 15) << 8) | buf[4] : -1;
    bool down = ok && buf[0] == 1 && x < 240 && y < 284 && (buf[1] >> 6) != 1;
    touch_sample(down, x, y);
    data->state = down ? LV_INDEV_STATE_PRESSED : LV_INDEV_STATE_RELEASED;
    if (down) data->point = (lv_point_t){x, y};
}

void board_init(void) {
    ESP_ERROR_CHECK(gpio_set_direction(GPIO_NUM_0, GPIO_MODE_INPUT));
    ESP_ERROR_CHECK(gpio_set_pull_mode(GPIO_NUM_0, GPIO_PULLUP_ONLY));
    ESP_ERROR_CHECK(gpio_set_direction(GPIO_NUM_40, GPIO_MODE_OUTPUT));
    ESP_ERROR_CHECK(gpio_set_level(GPIO_NUM_40, 0));
    ESP_ERROR_CHECK(gpio_set_direction(GPIO_NUM_39, GPIO_MODE_OUTPUT));
    ESP_ERROR_CHECK(gpio_set_level(GPIO_NUM_39, 0));
    sleep_ms(20);
    ESP_ERROR_CHECK(gpio_set_level(GPIO_NUM_39, 1));
    sleep_ms(100);
    i2c_master_bus_handle_t bus;
    i2c_master_bus_config_t buscfg = {
        .i2c_port = I2C_NUM_0, .sda_io_num = 15, .scl_io_num = 14,
        .clk_source = I2C_CLK_SRC_DEFAULT, .glitch_ignore_cnt = 7, .flags.enable_internal_pullup = true
    };
    ESP_ERROR_CHECK(i2c_new_master_bus(&buscfg, &bus));
    i2c_device_config_t tp = {.device_address = 0x15, .scl_speed_hz = 100000};
    ESP_ERROR_CHECK(i2c_master_bus_add_device(bus, &tp, &touch));
    // Some CST816D revisions sleep between gestures. Failed samples count as touch release.
    uint8_t awake[] = {0xfe, 1};
    (void)i2c_master_transmit(touch, awake, sizeof awake, 20);

    done = xSemaphoreCreateBinary();
    const size_t bytes = 240 * 24 * sizeof(uint16_t);
    spi_bus_config_t spi = {.mosi_io_num=7, .sclk_io_num=6, .miso_io_num=-1,
        .quadwp_io_num=-1, .quadhd_io_num=-1, .max_transfer_sz=bytes};
    ESP_ERROR_CHECK(spi_bus_initialize(SPI3_HOST, &spi, SPI_DMA_CH_AUTO));
    esp_lcd_panel_io_handle_t io;
    esp_lcd_panel_io_spi_config_t config = {.cs_gpio_num=5, .dc_gpio_num=4, .pclk_hz=24000000,
        .trans_queue_depth=2, .lcd_cmd_bits=8, .lcd_param_bits=8, .on_color_trans_done=sent};
    ESP_ERROR_CHECK(esp_lcd_new_panel_io_spi(SPI3_HOST, &config, &io));
    esp_lcd_panel_dev_config_t panel = {.reset_gpio_num=38,
        .rgb_ele_order=LCD_RGB_ELEMENT_ORDER_RGB, .bits_per_pixel=16};
    ESP_ERROR_CHECK(esp_lcd_new_panel_st7789(io, &panel, &lcd));
    ESP_ERROR_CHECK(esp_lcd_panel_reset(lcd));
    ESP_ERROR_CHECK(esp_lcd_panel_init(lcd));
    ESP_ERROR_CHECK(esp_lcd_panel_invert_color(lcd, true));
    ESP_ERROR_CHECK(esp_lcd_panel_disp_on_off(lcd, true));
    lv_init();
    lv_tick_set_cb(tick);
    lv_display_t *display = lv_display_create(240,284);
    uint8_t *buf = heap_caps_malloc(bytes, MALLOC_CAP_DMA | MALLOC_CAP_INTERNAL);
    if (!buf || !done || !display) abort();
    lv_display_set_buffers(display, buf, NULL, bytes, LV_DISPLAY_RENDER_MODE_PARTIAL);
    lv_display_set_flush_cb(display, flush);
    lv_indev_t *input = lv_indev_create();
    lv_indev_set_type(input, LV_INDEV_TYPE_POINTER);
    lv_indev_set_read_cb(input, read_touch);
    lv_timer_set_period(lv_indev_get_read_timer(input), 15);
    ESP_ERROR_CHECK(gpio_set_level(GPIO_NUM_40, 1));
}
