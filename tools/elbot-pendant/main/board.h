#pragma once
#include "lvgl.h"
#include "control.h"

void board_init(void);
bool boot_down(void);
int64_t now_ms(void);
void sleep_ms(int ms);
void touch_sample(bool down, int x, int y, uint32_t started);
void board_reset_view(bool login);
bool board_begin_hold(const lv_area_t *area, TouchMode mode);
JogReason board_touch_end(void);
unsigned board_touch_drops(void);
