#!/bin/sh
# Makes the streams with separate sound and video. Needs FFmpeg with libx264.
set -e
cd "$(dirname "$0")"
make() {
    ffmpeg -nostdin -v error -y -f lavfi -i testsrc2=size=160x90:rate=10:duration=4 \
        -f lavfi -i sine=frequency=440:duration=4 "$@"
}
V="-c:v libx264 -pix_fmt yuv420p -g 20 -bf 0"
A="-c:a aac -b:a 48k"
HLS="-f hls -hls_time 2 -hls_playlist_type vod"
make -map 0:v $V $HLS -hls_segment_type fmp4 -hls_fmp4_init_filename vinit.mp4 -hls_segment_filename v%d.m4s video.m3u8
make -map 1:a $A $HLS -hls_segment_type fmp4 -hls_fmp4_init_filename ainit.mp4 -hls_segment_filename a%d.m4s sound.m3u8
make -map 0:v $V $HLS -hls_segment_filename v%d.ts video-ts.m3u8
make -map 1:a $A $HLS -hls_segment_filename a%d.ts sound-ts.m3u8
make -map 0:v -map 1:a $V $A -f dash -seg_duration 2 -adaptation_sets "id=0,streams=v id=1,streams=a" dash.mpd
