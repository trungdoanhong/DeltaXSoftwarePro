#include "touch.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static const uint8_t down[] = {1,0,30,1,12};
static const uint8_t drift[] = {1,0x80,79,1,12};
static const uint8_t up[] = {1,0x40,30,1,12};

static unsigned reads, failures;
static const uint8_t *report;

static bool read_mock(uint8_t *result) {
    if (++reads <= failures) return false;
    memcpy(result,report,5);
    return true;
}

static void sample(TouchState *s, const uint8_t *point, unsigned fail, uint32_t t) {
    uint8_t result[5];
    reads = 0;
    failures = fail;
    report = point;
    bool ok = touch_read(read_mock,result);
    assert(reads == (fail ? 2 : 1));
    touch_feed(s,ok ? result : NULL,t);
}

static void jog_without_boot(void) {
    TouchState s = {0};
    bool more;
    sample(&s,down,0,5);
    uint32_t id = touch_next(&s,5,&more).id;
    assert(id && touch_begin_hold(&s,8,250,77,280,TOUCH_JOG,5));
    sample(&s,down,1,12);
    assert(touch_holding(&s,12) && s.drops == 0);
    sample(&s,up,0,16);
    assert(touch_end(&s,16) == JOG_RELEASE);
    assert(!touch_next(&s,16,&more).id);
    sample(&s,down,0,22);
    assert(touch_next(&s,22,&more).id != id);
    assert(!touch_begin_hold(&s,8,250,77,280,TOUCH_JOG,22));
    for (uint32_t t=25; t<=65; t+=5) sample(&s,up,0,t);
    assert(!touch_next(&s,65,&more).id);
    sample(&s,down,0,70);
    assert(touch_next(&s,70,&more).id);
    assert(touch_begin_hold(&s,8,250,77,280,TOUCH_JOG,70));
    sample(&s,down,2,78);
    assert(touch_end(&s,78) == JOG_TOUCH_IO && s.drops == 1);
    sample(&s,down,0,81);
    assert(!touch_holding(&s,81));
    assert(!touch_begin_hold(&s,8,250,77,280,TOUCH_JOG,81));

    s = (TouchState){0};
    sample(&s,down,0,5);
    assert(touch_next(&s,5,&more).id);
    assert(touch_begin_hold(&s,8,250,77,280,TOUCH_REVIEW,5));
}

static void login_during_refresh(void) {
    TouchState s={0};
    bool more;
    uint8_t key[]={1,0,112,0,90};
    uint8_t sign_in[]={1,0,148,1,5};
    uint8_t lift[]={0,0,0,0,0};
    touch_feed(&s,key,10);
    touch_feed(&s,lift,20);
    touch_reset_view(&s);
    s.login=true;
    assert(!touch_next(&s,25,&more).id);
    for (int k=0;k<8;k++) {
        key[2]=k%2 ? 192 : 112;
        touch_feed(&s,key,30+70*k);
        touch_feed(&s,lift,65+70*k);
    }
    touch_feed(&s,sign_in,590);
    touch_feed(&s,lift,640);
    for (int k=0;k<8;k++) {
        TouchPoint p=touch_next(&s,920,&more);
        assert(p.id && more && p.started==30+70*k && p.x==(k%2 ? 192 : 112));
        assert(!touch_next(&s,920,&more).id);
    }
    // An old Sign in tap cannot be replayed. Navigating away clears any
    // remaining password keys and restores the normal age limit.
    assert(!touch_next(&s,920,&more).id);
    touch_feed(&s,key,930);
    touch_feed(&s,lift,970);
    touch_reset_view(&s);
    assert(!s.login && !touch_next(&s,975,&more).id);
    touch_feed(&s,key,1000);
    touch_feed(&s,lift,1040);
    assert(!touch_next(&s,1320,&more).id);
}

int main(void) {
    login_during_refresh();
    jog_without_boot();
    TouchState s = {0};
    bool more;
    // A full tap in one display transfer is still delivered once, even near the bottom.
    touch_feed(&s,down,10);
    touch_feed(&s,up,21);
    TouchPoint p = touch_next(&s,58,&more);
    assert(more && p.id && p.x == 30 && p.y == 268);
    assert(!touch_begin_hold(&s,8,250,77,280,TOUCH_REVIEW,58));
    assert(!touch_next(&s,58,&more).id && !more);

    // A second finger-down does not authorize an older tap at the same position.
    touch_feed(&s,down,60);
    touch_feed(&s,up,70);
    touch_feed(&s,down,80);
    assert(touch_next(&s,81,&more).id && more);
    assert(!touch_begin_hold(&s,8,250,77,280,TOUCH_REVIEW,81));
    assert(!touch_next(&s,81,&more).id && more);
    uint32_t id = touch_next(&s,82,&more).id;
    assert(id && !more && touch_begin_hold(&s,8,250,77,280,TOUCH_REVIEW,82));
    touch_feed(&s,NULL,86);
    assert(!touch_holding(&s,86));
    touch_feed(&s,down,92);
    assert(touch_next(&s,93,&more).id == id && !touch_holding(&s,93));
    touch_feed(&s,up,102);
    assert(!touch_next(&s,103,&more).id);

    for (int event = 0; event < 4; ++event) {
        s = (TouchState){0};
        uint32_t t = 120+event*100;
        touch_feed(&s,down,t);
        assert(touch_next(&s,t,&more).id);
        assert(touch_begin_hold(&s,8,250,77,280,TOUCH_REVIEW,t));
        assert(touch_holding(&s,t));
        if (event == 0) touch_feed(&s,drift,t+5);
        if (event == 1) touch_reset_view(&s);
        if (event == 2) touch_feed(&s,up,t+5);
        if (event == 3) t += 25;
        assert(!touch_holding(&s,t+6));
        const JogReason expected[] = {JOG_SLIDE, JOG_CANCEL, JOG_RELEASE, JOG_SAMPLE_GAP};
        assert(touch_end(&s,t+6) == expected[event]);
        touch_feed(&s,down,t+10);
        assert(!touch_holding(&s,t+11));
        touch_feed(&s,up,t+12);
        touch_reset_view(&s);
    }
    s = (TouchState){0};
    touch_feed(&s,down,600);
    touch_reset_view(&s);
    touch_feed(&s,down,608);
    assert(!touch_next(&s,610,&more).id);
    touch_feed(&s,up,615);
    touch_feed(&s,down,630);
    touch_feed(&s,up,637);
    assert(!touch_next(&s,1000,&more).id);
    const uint8_t invalid[] = {1,0,10,1,28};
    touch_feed(&s,invalid,1100);
    assert(!touch_next(&s,1101,&more).id);
    touch_feed(&s,drift,1200);
    assert(touch_next(&s,1201,&more).id);
    touch_feed(&s,down,1208);
    assert(!touch_begin_hold(&s,8,250,77,280,TOUCH_REVIEW,1209)); // No sliding into a command.
    // A steady contact should survive a long hold without being counted twice.
    // Exercise wraparound and a display that only reads every 49 ms.
    s = (TouchState){0};
    uint32_t start = UINT32_MAX-1000;
    touch_feed(&s,down,start);
    id = touch_next(&s,start,&more).id;
    assert(id && touch_begin_hold(&s,8,250,77,280,TOUCH_REVIEW,start));
    for (uint32_t i=1; i<=430; ++i) {
        uint32_t now = start + i*7;
        touch_feed(&s,down,now);
        if (i%7 == 0) assert(touch_next(&s,now,&more).id == id && !more);
        assert(touch_holding(&s,now));
    }
    touch_feed(&s,up,start+3011);
    assert(!touch_holding(&s,start+3011));
    assert(!touch_next(&s,start+3011,&more).id && !more);
    // Only a fresh, stable lift after a short Jog gesture may become a step.
    for (int variant=0;variant<6;variant++) {
        s=(TouchState){0};
        sample(&s,down,0,5);
        assert(touch_next(&s,5,&more).id && touch_begin_hold(&s,8,250,77,280,TOUCH_JOG,5));
        for(uint32_t t=10;t<95;t+=5) sample(&s,down,0,t);
        if (variant==1) sample(&s,drift,0,92);
        if (variant==2) sample(&s,down,2,92);
        if (variant==3) touch_reset_view(&s);
        sample(&s,up,0,95);
        if (!variant) assert(touch_end(&s,95)==JOG_TAP_WAIT);
        if (variant==4) sample(&s,down,0,98);
        for(uint32_t t=variant==5?120:100;t<=130;t+=5) sample(&s,up,0,t);
        assert((touch_end(&s,130)==JOG_STEP)==(variant==0));
        assert(touch_end(&s,160)!=JOG_STEP);
    }
    for(int n=0;n<5;n++) {
        s=(TouchState){0};
        sample(&s,down,0,5);
        assert(touch_next(&s,5,&more).id);
        TouchMode mode=n==0 ? TOUCH_REVIEW : TOUCH_RELEASE;
        assert(touch_begin_hold(&s,8,250,77,280,mode,5));
        unsigned up_at=n==0?85:n==1?2000:2005;
        for(unsigned t=10;t<up_at;t+=5)
            sample(&s,n==3 && t==1100 ? drift : down,n==4 && t==1100 ? 2 : 0,t);
        for(unsigned t=up_at;t<=up_at+35;t+=5) sample(&s,up,0,t);
        JogReason expected=n==0?TOUCH_CONFIRMED:n==1?JOG_RELEASE:n==2?RELEASE_CONFIRMED:n==3?JOG_SLIDE:JOG_TOUCH_IO;
        assert(touch_end(&s,up_at+35)==expected);
        sample(&s,down,0,up_at+40);
        assert(touch_end(&s,up_at+40)!=RELEASE_CONFIRMED && touch_end(&s,up_at+40)!=TOUCH_CONFIRMED);
    }
    puts("Touch-only Jog, reviewed taps, motor hold, lost samples and view changes passed");
}
