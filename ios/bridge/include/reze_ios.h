#ifndef REZE_IOS_H
#define REZE_IOS_H

#include <stddef.h>
#include <stdint.h>

/// Runs one function of Reze's shared core. `request` is UTF-8 JSON with an
/// "op"; the answer is UTF-8 JSON, or for pictures the packed pixels
/// `Raster::pack` describes. `blob` is raw input bytes (a file), or null.
/// The answer is freed with `reze_free`.
uint8_t *_Nullable reze_call(const uint8_t *_Nonnull request, size_t request_length,
                             const uint8_t *_Nullable blob, size_t blob_length,
                             size_t *_Nonnull length);

void reze_free(uint8_t *_Nullable bytes, size_t length);

#endif
