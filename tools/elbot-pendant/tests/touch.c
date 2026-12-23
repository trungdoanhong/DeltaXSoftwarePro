#include "touch.h"
#include <assert.h>
#include <stdio.h>

static const uint8_t down[] = {1,0,30,1,12};
static const uint8_t drift[] = {1,0x80,79,1,12};
static const uint8_t up[] = {1,0x40,30,1,12};

int main(void) {
    TouchState s = {0};
    bool more;
    // A full tap in one display transfer is still delivered once, even near the bottom.
    touch_feed(&s,down,true,10);
    touch_feed(&s,up,true,21);
    TouchPoint p = touch_next(&s,58,&more);
    assert(more && p.id && p.x == 30 && p.y == 268);
    assert(!touch_begin_hold(&s,8,250,77,280,58));
    assert(!touch_next(&s,58,&more).id && !more);

    // A second finger-down does not authorize an older tap at the same position.
    touch_feed(&s,down,true,60);
    touch_feed(&s,up,true,70);
    touch_feed(&s,down,true,80);
    assert(touch_next(&s,81,&more).id && more);
    assert(!touch_begin_hold(&s,8,250,77,280,81));
    assert(!touch_next(&s,81,&more).id && more);
    uint32_t id = touch_next(&s,82,&more).id;
    assert(id && !more && touch_begin_hold(&s,8,250,77,280,82));
    touch_feed(&s,NULL,true,86);
    assert(!touch_holding(&s,86));
    touch_feed(&s,down,true,92);
    assert(touch_next(&s,93,&more).id == id && !touch_holding(&s,93));
    touch_feed(&s,up,true,102);
    assert(!touch_next(&s,103,&more).id);

    for (int event = 0; event < 4; ++event) {
        uint32_t t = 120+event*100;
        touch_feed(&s,down,true,t);
        assert(touch_next(&s,t,&more).id);
        assert(touch_begin_hold(&s,8,250,77,280,t));
        assert(touch_holding(&s,t));
        if (event == 0) touch_feed(&s,drift,true,t+5);
        if (event == 1) touch_feed(&s,down,false,t+5);
        if (event == 2) touch_feed(&s,up,true,t+5);
        if (event == 3) t += 25;
        assert(!touch_holding(&s,t+6));
        touch_feed(&s,down,true,t+10);
        assert(!touch_holding(&s,t+11));
        touch_feed(&s,up,true,t+12);
        touch_reset_view(&s);
    }
    touch_feed(&s,down,true,600);
    touch_reset_view(&s);
    touch_feed(&s,down,true,608);
    assert(!touch_next(&s,610,&more).id);
    touch_feed(&s,up,true,615);
    touch_feed(&s,down,true,630);
    touch_feed(&s,up,true,637);
    assert(!touch_next(&s,1000,&more).id);
    const uint8_t invalid[] = {1,0,10,1,28};
    touch_feed(&s,invalid,true,1100);
    assert(!touch_next(&s,1101,&more).id);
    touch_feed(&s,drift,true,1200);
    assert(touch_next(&s,1201,&more).id);
    touch_feed(&s,down,true,1208);
    assert(!touch_begin_hold(&s,8,250,77,280,1209)); // No sliding into a command.
    // A steady contact should survive a long hold without being counted twice.
    // Exercise wraparound and a display that only reads every 49 ms.
    s = (TouchState){0};
    uint32_t start = UINT32_MAX-1000;
    touch_feed(&s,down,true,start);
    id = touch_next(&s,start,&more).id;
    assert(id && touch_begin_hold(&s,8,250,77,280,start));
    for (uint32_t i=1; i<=430; ++i) {
        uint32_t now = start + i*7;
        touch_feed(&s,down,true,now);
        if (i%7 == 0) assert(touch_next(&s,now,&more).id == id && !more);
        assert(touch_holding(&s,now));
    }
    touch_feed(&s,up,true,start+3011);
    assert(!touch_holding(&s,start+3011));
    assert(!touch_next(&s,start+3011,&more).id && !more);
    puts("Touch queue, release, drift, BOOT, lost samples and view changes passed");
}
