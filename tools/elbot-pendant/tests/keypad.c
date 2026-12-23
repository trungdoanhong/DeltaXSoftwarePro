#include "keypad.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    Keypad p;
    keypad_begin(&p, 32, false);
    keypad_press(&p,2,0);
    keypad_press(&p,2,200);
    keypad_press(&p,2,300);
    keypad_press(&p,2,300+TAP_MS);
    keypad_press(&p,8,1400);
    assert(!strcmp(p.text,"cat"));
    keypad_press(&p,HASH,1500);
    keypad_press(&p,8,1505);
    keypad_press(&p,STAR,1510);
    keypad_press(&p,2,1520);
    keypad_press(&p,STAR,1530);
    keypad_press(&p,HASH,1540);
    keypad_press(&p,7,1550);
    keypad_press(&p,7,1560);
    assert(!strcmp(p.text,"catT@77"));
    keypad_press(&p,ERASE_CHAR,1570);
    assert(!strcmp(p.text,"catT@7"));
    bool found[128] = {0};
    for (int m=LOWER;m<=SYMBOL;m++) {
        p.mode = m;
        for (unsigned k=0;k<10;k++)
            for (const char *c=keypad_group(&p,k);*c;c++) found[(unsigned char)*c] = true;
    }
    for(int i=32;i<=126;i++) assert(found[i]);
    keypad_begin(&p,6,true);
    keypad_press(&p,STAR,0);
    keypad_press(&p,HASH,0);
    for(int i=0;i<6;i++) assert(keypad_press(&p,0,i));
    assert(!strcmp(p.text,"000000") && !keypad_press(&p,2,25));
    keypad_begin(&p,1,false);
    assert(keypad_press(&p,7,0) && keypad_press(&p,7,1));
    assert(!strcmp(p.text,"q") && !keypad_press(&p,9,2));
    puts("Multi-tap, timeout, modes, ASCII coverage, PIN and input limits passed");
}
