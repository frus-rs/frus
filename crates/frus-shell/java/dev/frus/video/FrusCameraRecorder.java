package dev.frus.video;

import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.Image;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.media.MediaFormat;
import android.media.MediaMuxer;
import android.media.MediaRecorder;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;

/**
 * Recording a video from the camera (milestone 1035): H.264 pictures and AAC sound in an MPEG-4
 * file, through the platform's encoders.
 *
 * <p>The native side gives the pictures, on the camera's thread: {@link #input} lends the
 * encoder's next picture, which it fills, and {@link #queue} sends it. The microphone is read
 * here, on a thread of its own. Every method may throw; the native side turns what is thrown
 * into an error.
 */
public final class FrusCameraRecorder {
    private static final String AVC = "video/avc";
    private static final String AAC = "audio/mp4a-latm";
    private static final int SAMPLE_RATE = 44100;
    /** Samples of a chunk of sound: what an AAC frame holds. */
    private static final int CHUNK = 1024;
    private static final int END = MediaCodec.BUFFER_FLAG_END_OF_STREAM;

    /** An encoder, and where what it gives goes. */
    private static final class Track {
        final MediaCodec codec;
        final MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        MediaFormat format;
        int index = -1;
        long last = -1;

        Track(MediaCodec codec) {
            this.codec = codec;
        }
    }

    /** What an encoder gave before the file knew every track. */
    private static final class Early {
        final Track track;
        final ByteBuffer data;
        final MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();

        Early(Track track, ByteBuffer from, MediaCodec.BufferInfo of) {
            this.track = track;
            data = ByteBuffer.allocateDirect(of.size);
            data.put(from);
            data.flip();
            info.set(0, of.size, of.presentationTimeUs, of.flags);
        }
    }

    private final MediaMuxer muxer;
    private Track video;
    private Track sound;
    private AudioRecord microphone;
    private Thread listener;
    private final List<Early> early = new ArrayList<>();
    private boolean writing;
    private volatile boolean stopping;
    private volatile boolean paused;
    private volatile Exception failure;

    /** Until the first picture, then the time the recording began, moved on by each pause. */
    private long origin = -1;
    private long pausedAt = -1;

    private int input = -1;
    private int inputSize;

    private FrusCameraRecorder(MediaMuxer muxer) {
        this.muxer = muxer;
    }

    /** Starts the encoders; {@code soundRate} is 0 without the microphone. */
    public static FrusCameraRecorder start(String path, int width, int height, int degrees,
            int bitRate, int soundRate) throws Exception {
        MediaMuxer muxer = new MediaMuxer(path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4);
        FrusCameraRecorder self = new FrusCameraRecorder(muxer);
        try {
            muxer.setOrientationHint(degrees);
            self.video = new Track(videoEncoder(width, height, bitRate));
            if (soundRate > 0) {
                self.openSound(soundRate);
            }
        } catch (Exception e) {
            self.release();
            throw e;
        }
        return self;
    }

    /** The first encoder that takes the size: the hardware's come first in the list. */
    private static MediaCodec videoEncoder(int width, int height, int bitRate) throws Exception {
        MediaFormat format = MediaFormat.createVideoFormat(AVC, width, height);
        format.setInteger(MediaFormat.KEY_COLOR_FORMAT,
                MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible);
        format.setInteger(MediaFormat.KEY_BIT_RATE, bitRate);
        format.setInteger(MediaFormat.KEY_FRAME_RATE, 30);
        format.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1);
        // What the pictures hold, at every size: unsaid, a player takes 720p for BT.709.
        format.setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT601_PAL);
        format.setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED);
        format.setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO);
        Exception refused = null;
        for (MediaCodecInfo info : new MediaCodecList(MediaCodecList.REGULAR_CODECS)
                .getCodecInfos()) {
            if (!info.isEncoder()) {
                continue;
            }
            boolean avc = false;
            for (String type : info.getSupportedTypes()) {
                avc |= type.equalsIgnoreCase(AVC);
            }
            if (!avc || !info.getCapabilitiesForType(AVC).getVideoCapabilities()
                    .isSizeSupported(width, height)) {
                continue;
            }
            MediaCodec codec = null;
            try {
                codec = MediaCodec.createByCodecName(info.getName());
                codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
                codec.start();
                return codec;
            } catch (IOException | RuntimeException e) {
                refused = e;
                if (codec != null) {
                    codec.release();
                }
            }
        }
        if (refused != null) {
            throw refused;
        }
        throw new IOException("no H.264 encoder takes " + width + "x" + height);
    }

    private void openSound(int bitRate) throws Exception {
        int smallest = AudioRecord.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT);
        microphone = new AudioRecord(MediaRecorder.AudioSource.CAMCORDER, SAMPLE_RATE,
                AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT,
                Math.max(smallest, CHUNK * 2) * 4);
        if (microphone.getState() != AudioRecord.STATE_INITIALIZED) {
            throw new NoMicrophone();
        }
        MediaFormat format = MediaFormat.createAudioFormat(AAC, SAMPLE_RATE, 1);
        format.setInteger(MediaFormat.KEY_AAC_PROFILE,
                MediaCodecInfo.CodecProfileLevel.AACObjectLC);
        format.setInteger(MediaFormat.KEY_BIT_RATE, bitRate);
        format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, CHUNK * 2);
        MediaCodec codec = MediaCodec.createEncoderByType(AAC);
        sound = new Track(codec);
        codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
        codec.start();
        microphone.startRecording();
        if (microphone.getRecordingState() != AudioRecord.RECORDSTATE_RECORDING) {
            throw new NoMicrophone();
        }
        listener = new Thread(this::listen, "frus-camera-sound");
        listener.start();
    }

    /** Said by its name to the native side. */
    static final class NoMicrophone extends IOException {
        NoMicrophone() {
            super("the microphone is not free");
        }
    }

    /** The microphone's thread: every chunk heard while the recording runs is encoded. */
    private void listen() {
        byte[] chunk = new byte[CHUNK * 2];
        long next = 0;
        try {
            while (!stopping) {
                int read = microphone.read(chunk, 0, chunk.length);
                if (read < 0) {
                    throw new IOException("the microphone stopped (" + read + ")");
                }
                long heard = now();
                if (read == 0 || heard < 0) {
                    continue;
                }
                long length = read / 2 * 1000000L / SAMPLE_RATE;
                // Chunks do not arrive as evenly as they were heard: a small gap is only that.
                if (heard - length > next + 80000) {
                    next = heard - length;
                }
                feedSound(chunk, read, next, 0);
                next += length;
            }
            feedSound(chunk, 0, next, END);
            while (!drain(sound, 10000)) {
                // Until the encoder has given everything.
            }
        } catch (Exception e) {
            failure = e;
        }
    }

    private void feedSound(byte[] chunk, int length, long at, int flags) {
        // The encoder is much faster than the sound: a buffer is soon free.
        for (int tries = 0; tries < 100; tries++) {
            int index = sound.codec.dequeueInputBuffer(10000);
            drain(sound, 0);
            if (index >= 0) {
                sound.codec.getInputBuffer(index).put(chunk, 0, length);
                sound.codec.queueInputBuffer(index, 0, length, at, flags);
                return;
            }
        }
        throw new IllegalStateException("the sound encoder takes no more");
    }

    /** Microseconds recorded so far, pauses left out; -1 before the first picture or paused. */
    private synchronized long now() {
        return origin < 0 || paused ? -1 : (System.nanoTime() - origin) / 1000;
    }

    /** Pauses: pictures are not asked for, and what the microphone hears is left out. */
    public synchronized void pause() {
        if (!paused) {
            paused = true;
            pausedAt = System.nanoTime();
        }
    }

    /** Resumes after {@link #pause}. */
    public synchronized void resume() {
        if (paused) {
            paused = false;
            if (origin >= 0) {
                origin += System.nanoTime() - pausedAt;
            }
        }
    }

    /** The picture to fill, or null when the encoder is behind: this one is left out. */
    public Image input() throws Exception {
        if (failure != null) {
            throw failure;
        }
        drain(video, 0);
        if (input < 0) {
            input = video.codec.dequeueInputBuffer(0);
        }
        if (input < 0) {
            return null;
        }
        inputSize = video.codec.getInputBuffer(input).capacity();
        return video.codec.getInputImage(input);
    }

    /** Sends the picture {@link #input} gave. */
    public void queue() {
        synchronized (this) {
            if (origin < 0) {
                origin = System.nanoTime();
            }
        }
        long at = Math.max(now(), video.last + 1);
        video.last = at;
        video.codec.queueInputBuffer(input, 0, inputSize, at, 0);
        input = -1;
        drain(video, 0);
    }

    /** Writes what the encoder has ready; true at its end. */
    private boolean drain(Track track, long wait) {
        while (true) {
            int index = track.codec.dequeueOutputBuffer(track.info, wait);
            if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                track.format = track.codec.getOutputFormat();
                begin(false);
            } else if (index >= 0) {
                MediaCodec.BufferInfo info = track.info;
                // The encoder's settings are in its format already.
                if (info.size > 0 && (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) == 0) {
                    ByteBuffer data = track.codec.getOutputBuffer(index);
                    data.position(info.offset);
                    data.limit(info.offset + info.size);
                    write(track, data, info);
                }
                track.codec.releaseOutputBuffer(index, false);
                if ((info.flags & END) != 0) {
                    return true;
                }
            } else if (index == MediaCodec.INFO_TRY_AGAIN_LATER) {
                return false;
            }
        }
    }

    /**
     * Opens the file once every track is known, and writes what came before. At the end
     * ({@code anyway}), a microphone that gave nothing is not waited for.
     */
    private synchronized void begin(boolean anyway) {
        if (writing || video.format == null
                || (sound != null && sound.format == null && !anyway)) {
            return;
        }
        video.index = muxer.addTrack(video.format);
        if (sound != null && sound.format != null) {
            sound.index = muxer.addTrack(sound.format);
        }
        muxer.start();
        writing = true;
        for (Early one : early) {
            write(one.track, one.data, one.info);
        }
        early.clear();
    }

    private synchronized void write(Track track, ByteBuffer data, MediaCodec.BufferInfo info) {
        if (!writing) {
            early.add(new Early(track, data, info));
        } else if (track.index >= 0) {
            muxer.writeSampleData(track.index, data, info);
        }
    }

    /** Stops and closes the file; false when no picture was recorded. */
    public boolean stop() throws Exception {
        stopping = true;
        try {
            if (listener != null) {
                listener.join();
            }
            if (video.last < 0) {
                return false;
            }
            for (int tries = 0; input < 0 && tries < 200; tries++) {
                drain(video, 0);
                input = video.codec.dequeueInputBuffer(10000);
            }
            if (input < 0) {
                throw new IllegalStateException("the video encoder takes no more");
            }
            video.codec.queueInputBuffer(input, 0, 0, video.last + 1, END);
            long until = System.nanoTime() + 10000000000L;
            while (!drain(video, 10000)) {
                if (System.nanoTime() > until) {
                    throw new IllegalStateException("the video encoder did not finish");
                }
            }
            begin(true);
            if (!writing) {
                return false;
            }
            muxer.stop();
            writing = false;
        } finally {
            release();
        }
        if (failure != null) {
            throw failure;
        }
        return true;
    }

    private void release() {
        stopping = true;
        if (listener != null) {
            try {
                listener.join();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }
        if (microphone != null) {
            microphone.release();
        }
        if (sound != null) {
            sound.codec.release();
        }
        if (video != null) {
            video.codec.release();
        }
        try {
            muxer.release();
        } catch (RuntimeException e) {
            // Nothing was written: there is no file to close.
        }
    }
}
