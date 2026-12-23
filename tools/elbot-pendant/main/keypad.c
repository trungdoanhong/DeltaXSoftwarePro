#include "keypad.h"
#include <string.h>

// 0..9 in telephone order by digit. Every printable ASCII character is reachable.
static const char *const groups[][10] = {
    {" 0", ".,?!1", "abc2", "def3", "ghi4", "jkl5", "mno6", "pqrs7", "tuv8", "wxyz9"},
    {" 0", ".,?!1", "ABC2", "DEF3", "GHI4", "JKL5", "MNO6", "PQRS7", "TUV8", "WXYZ9"},
    {"0","1","2","3","4","5","6","7","8","9"},
    {" ~`|", ".,?!", "@#$", "%^&", "*()", "-_+", "=/\\", ":;'", "\"<>", "[]{}"}
};

void keypad_begin(Keypad *p, unsigned limit, bool numeric) {
    *p = (Keypad){.numeric=numeric, .mode=numeric ? NUMBER : LOWER,
                  .limit=limit < sizeof p->text ? limit : sizeof p->text - 1};
}

const char *keypad_group(const Keypad *p, unsigned digit) {
    return digit < 10 ? groups[p->mode][digit] : "";
}

const char *keypad_mode(const Keypad *p) {
    static const char *const modes[] = {"abc", "ABC", "123", "@#!"};
    return modes[p->mode];
}

bool keypad_press(Keypad *p, unsigned key, int64_t now) {
    if (key >= STAR) {
        p->until = 0;
        if (key == ERASE_CHAR) {
            if (p->length) p->text[--p->length] = 0;
        } else if (!p->numeric && key == HASH) {
            p->mode = p->mode == LOWER ? UPPER : p->mode == UPPER ? NUMBER : LOWER;
        } else if (!p->numeric && key == STAR) {
            if (p->mode == SYMBOL) p->mode = p->previous;
            else { p->previous = p->mode; p->mode = SYMBOL; }
        }
        return true;
    }
    const char *letters = keypad_group(p, key);
    if (p->length && key == p->last && now < p->until) {
        p->index = (p->index + 1) % strlen(letters);
    } else {
        if (p->length >= p->limit) return false;
        p->length++;
        p->index = 0;
    }
    p->text[p->length-1] = letters[p->index];
    p->last = key;
    p->until = p->mode == NUMBER ? 0 : now + TAP_MS;
    return true;
}
