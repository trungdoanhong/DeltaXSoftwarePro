#pragma once
#include <stdbool.h>
#include <stdint.h>

enum { STAR = 10, HASH, ERASE_CHAR, TAP_MS = 850 };
typedef enum { LOWER, UPPER, NUMBER, SYMBOL } InputMode;
typedef struct {
    char text[96];
    unsigned length, limit, last, index;
    int64_t until;
    InputMode mode, previous;
    bool numeric;
} Keypad;

void keypad_begin(Keypad *p, unsigned limit, bool numeric);
bool keypad_press(Keypad *p, unsigned key, int64_t now);
const char *keypad_group(const Keypad *p, unsigned digit);
const char *keypad_mode(const Keypad *p);
