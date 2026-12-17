package dev.frus.video;

import android.media.MediaRecorder;
import android.os.Build;

import java.io.File;

/**
 * Recording from the microphone (milestone 903): the platform's {@code MediaRecorder}, AAC in an
 * MPEG-4 file ({@code .m4a}).
 *
 * <p>A pipe, not a policy: the native side checks the permission, picks the file and the
 * quality, and keeps the time. One instance per recording. Every method may throw; the native
 * side turns what is thrown into an error.
 */
public final class FrusRecorder {
    private final MediaRecorder recorder;
    private final String path;
    private boolean started;

    private FrusRecorder(MediaRecorder recorder, String path) {
        this.recorder = recorder;
        this.path = path;
    }

    /** Prepares and starts a recording into {@code path}. */
    public static FrusRecorder start(String path, int sampleRate, int channels, int bitRate)
            throws Exception {
        File parent = new File(path).getParentFile();
        if (parent != null) {
            parent.mkdirs();
        }
        @SuppressWarnings("deprecation")
        MediaRecorder recorder = new MediaRecorder();
        FrusRecorder self = new FrusRecorder(recorder, path);
        try {
            recorder.setAudioSource(MediaRecorder.AudioSource.MIC);
            recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4);
            recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC);
            recorder.setAudioSamplingRate(sampleRate);
            recorder.setAudioChannels(channels);
            recorder.setAudioEncodingBitRate(bitRate);
            recorder.setOutputFile(path);
            recorder.prepare();
            recorder.start();
            self.started = true;
        } catch (Exception e) {
            recorder.release();
            new File(path).delete();
            throw e;
        }
        return self;
    }

    /** Pauses (Android 7 and later). */
    public void pause() {
        if (Build.VERSION.SDK_INT >= 24) {
            recorder.pause();
        }
    }

    /** Resumes after {@link #pause}. */
    public void resume() {
        if (Build.VERSION.SDK_INT >= 24) {
            recorder.resume();
        }
    }

    /** The loudest the microphone heard since the last call, 0 to 32767. */
    public int maxAmplitude() {
        try {
            return recorder.getMaxAmplitude();
        } catch (RuntimeException e) {
            return 0;
        }
    }

    /**
     * Stops and closes the file. Returns false, and deletes the file, when nothing was recorded
     * (the recorder throws when stopped too soon).
     */
    public boolean stop() {
        boolean kept = true;
        try {
            if (started) {
                recorder.stop();
            }
        } catch (RuntimeException e) {
            kept = false;
        } finally {
            started = false;
            recorder.release();
        }
        if (!kept) {
            new File(path).delete();
        }
        return kept;
    }
}
