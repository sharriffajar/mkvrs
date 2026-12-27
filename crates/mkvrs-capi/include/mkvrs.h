#ifndef MKVRS_H
#define MKVRS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define MKVRS_OK 0
#define MKVRS_ERR_NULL -1
#define MKVRS_ERR_PARSE -2
#define MKVRS_ERR_BOUNDS -3
#define MKVRS_ERR_INVALID_ARG -4
#define MKVRS_ERR_PANIC -99

typedef struct MkvrsHandle MkvrsHandle;
typedef struct MkvrsMuxer MkvrsMuxer;

typedef struct {
    uint64_t number;
    uint64_t track_type;
    uint64_t pixel_width;
    uint64_t pixel_height;
    double sampling_frequency;
    uint64_t channels;
    size_t codec_id_len;
    size_t codec_private_len;
} MkvrsTrackInfo;

typedef struct {
    uint64_t track_number;
    int64_t timestamp_ns;
    int64_t duration_ns;
    uint8_t is_keyframe;
    uint8_t is_discardable;
    uint8_t is_invisible;
    size_t data_len;
} MkvrsPacketInfo;

const char *mkvrs_version(void);

MkvrsHandle *mkvrs_open(const uint8_t *data, size_t len, int *out_err);
void mkvrs_close(MkvrsHandle *handle);

int mkvrs_doc_type(const MkvrsHandle *handle);
uint64_t mkvrs_timecode_scale(const MkvrsHandle *handle);
double mkvrs_duration_ns(const MkvrsHandle *handle);

size_t mkvrs_track_count(const MkvrsHandle *handle);
int mkvrs_track_info(const MkvrsHandle *handle, size_t index, MkvrsTrackInfo *out_info);

size_t mkvrs_packet_count(const MkvrsHandle *handle);
int mkvrs_packet_info(const MkvrsHandle *handle, size_t index, MkvrsPacketInfo *out_info);
int mkvrs_packet_copy_data(const MkvrsHandle *handle, size_t index, uint8_t *out_buf, size_t buf_len);

size_t mkvrs_cue_count(const MkvrsHandle *handle);
size_t mkvrs_tag_count(const MkvrsHandle *handle);

MkvrsMuxer *mkvrs_mux_new(uint8_t is_webm);
int mkvrs_mux_add_track(
    MkvrsMuxer *muxer,
    uint64_t number,
    uint64_t track_type,
    const char *codec_id,
    uint64_t pixel_width,
    uint64_t pixel_height,
    double sampling_frequency,
    uint64_t channels
);
int mkvrs_mux_add_packet(
    MkvrsMuxer *muxer,
    uint64_t track_number,
    int64_t timestamp_ns,
    uint8_t is_keyframe,
    const uint8_t *data,
    size_t len
);
int mkvrs_mux_finish(MkvrsMuxer *muxer, uint8_t **out_ptr, size_t *out_len);
void mkvrs_mux_free(MkvrsMuxer *muxer);
void mkvrs_buffer_free(uint8_t *ptr, size_t len);

#ifdef __cplusplus
}
#endif

#endif /* MKVRS_H */
