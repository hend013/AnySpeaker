// One fixed-size 48 kHz stereo decoder per browser session. No heap or WASI calls.
#include <stdint.h>
#include <opus.h>

static _Alignas(16) unsigned char storage[65536];
static unsigned char packet[240];
static opus_int16 pcm[480 * 2];

int reset(void) {
    if (opus_decoder_get_size(2) > (int)sizeof(storage)) return OPUS_ALLOC_FAIL;
    return opus_decoder_init((OpusDecoder *)storage, 48000, 2);
}
unsigned char *input(void) { return packet; }
opus_int16 *output(void) { return pcm; }
int decode(void) {
    return opus_decode((OpusDecoder *)storage, packet, sizeof(packet), pcm, 480, 0);
}
