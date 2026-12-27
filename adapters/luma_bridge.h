#ifndef LUMA_BRIDGE_H
#define LUMA_BRIDGE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Pass one UTF-8 request, up to 1 MiB. The byte count excludes the NUL.
 * The reply is a NUL-terminated UTF-8 object. Check "error" before use.
 * Each successful open owns an independent id until a matching close.
 * NULL indicates invalid input pointer or oversized request. */
char *luma_request_v1(const uint8_t *input, size_t size);

/* Release exactly one unmodified reply, including error replies. NULL is OK. */
void luma_free_v1(char *reply);

/* Copy asset index from the opening reply's bundle.assets. Returns 1 on
 * success and 0 for a closed id, invalid index or incorrect buffer length.
 * Expected size = width * height * 4. Straight RGBA8, top row first. */
uint8_t luma_rgba_v1(uint32_t id, uint32_t index, uint8_t *out, size_t size);

#ifdef __cplusplus
}
#endif
#endif
