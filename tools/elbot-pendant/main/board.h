#pragma once
#include "lvgl.h"
#include "control.h"

void board_init(void);
bool boot_down(void);
int64_t now_ms(void);
void sleep_ms(int ms);
void touch_sample(bool down, int x, int y);
