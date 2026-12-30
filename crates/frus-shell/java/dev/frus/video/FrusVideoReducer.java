package dev.frus.video;

import android.graphics.SurfaceTexture;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import android.media.MediaMuxer;
import android.opengl.EGL14;
import android.opengl.EGLConfig;
import android.opengl.EGLContext;
import android.opengl.EGLDisplay;
import android.opengl.EGLExt;
import android.opengl.EGLSurface;
import android.opengl.GLES11Ext;
import android.opengl.GLES20;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.view.Surface;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.FloatBuffer;
import java.nio.ShortBuffer;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;

/**
 * Makes a video smaller (milestone 1046): decoded into a texture, drawn at the new size into the
 * encoder, and written as H.264 in an MPEG-4 file. AAC sound is copied as it is; any other is
 * written again.
 *
 * <p>The native side does it a {@link #step} at a time, on one thread, so that it can say how far
 * it is and give up. Every method may throw; the native side turns what is thrown into an error.
 */
public final class FrusVideoReducer {
    private static final String AVC = "video/avc";
    private static final String AAC = "audio/mp4a-latm";
    private static final int END = MediaCodec.BUFFER_FLAG_END_OF_STREAM;
    /** How long a decoder and an encoder may stay without a word, in nanoseconds. */
    private static final long PATIENCE = 15000000000L;

    /** Held as the file holds it, before it is turned. */
    public int width;
    public int height;
    /** Clockwise, to stand upright. */
    public int degrees;
    /** Bits a second of the pictures; 0 when the file does not say. */
    public int bitRate;
    /** Microseconds; 0 when the file does not say. */
    public long duration;
    /** How far the pictures are, in microseconds. */
    public long at;

    /** A track of the new file. */
    private static final class Track {
        MediaFormat format;
        int index = -1;
        boolean ended;
        long last = -1;
    }

    /** What came before the file knew every track. */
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

    private final MediaExtractor pictures = new MediaExtractor();
    private MediaExtractor sound;
    private MediaFormat pictureFormat;
    private MediaFormat decoded;
    private MediaFormat soundFormat;
    private MediaCodec decoder;
    private MediaCodec encoder;
    private MediaCodec soundDecoder;
    private MediaCodec soundEncoder;
    private MediaMuxer muxer;
    private Canvas canvas;
    private final Track video = new Track();
    private Track audio;
    private final List<Early> early = new ArrayList<>();
    private final MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
    private boolean writing;
    private boolean picturesRead;
    private boolean picturesDrawn;
    private boolean coloured;
    private long moved;

    private ByteBuffer copy;
    private boolean soundRead;
    private boolean soundDecoded;
    private int soundOut = -1;
    private final MediaCodec.BufferInfo soundInfo = new MediaCodec.BufferInfo();
    private int soundChannels;
    private int soundRate;

    private FrusVideoReducer() {
    }

    /** Opens a file or an address, to know what it is. */
    public static FrusVideoReducer open(String from) throws Exception {
        FrusVideoReducer self = new FrusVideoReducer();
        try {
            self.pictures.setDataSource(from, new HashMap<String, String>());
            int picture = find(self.pictures, "video/");
            if (picture < 0) {
                throw new IOException("there is no picture in it");
            }
            self.pictures.selectTrack(picture);
            MediaFormat format = self.pictures.getTrackFormat(picture);
            self.pictureFormat = format;
            self.width = format.getInteger(MediaFormat.KEY_WIDTH);
            self.height = format.getInteger(MediaFormat.KEY_HEIGHT);
            self.degrees = number(format, MediaFormat.KEY_ROTATION, 0);
            self.bitRate = number(format, MediaFormat.KEY_BIT_RATE, 0);
            self.duration = format.containsKey(MediaFormat.KEY_DURATION)
                    ? format.getLong(MediaFormat.KEY_DURATION) : 0;
            MediaExtractor sound = new MediaExtractor();
            self.sound = sound;
            sound.setDataSource(from, new HashMap<String, String>());
            int heard = find(sound, "audio/");
            if (heard >= 0) {
                sound.selectTrack(heard);
                self.soundFormat = sound.getTrackFormat(heard);
            }
        } catch (Exception e) {
            self.release();
            throw e;
        }
        return self;
    }

    private static int find(MediaExtractor in, String kind) {
        for (int i = 0; i < in.getTrackCount(); i++) {
            String mime = in.getTrackFormat(i).getString(MediaFormat.KEY_MIME);
            if (mime != null && mime.startsWith(kind)) {
                return i;
            }
        }
        return -1;
    }

    private static int number(MediaFormat format, String key, int otherwise) {
        try {
            return format.containsKey(key) ? format.getInteger(key) : otherwise;
        } catch (ClassCastException e) {
            // Some files give the pictures a second as a fraction.
            return Math.round(format.getFloat(key));
        }
    }

    /**
     * Gets everything ready to write {@code to}; {@code soundBits} is 0 to leave the sound out.
     * {@link #width} and {@link #height} are then the new ones, still before it is turned.
     */
    public void begin(String to, int newWidth, int newHeight, int bits, int soundBits)
            throws Exception {
        muxer = new MediaMuxer(to, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4);
        muxer.setOrientationHint(degrees);
        int rate = Math.max(1, Math.min(120,
                number(pictureFormat, MediaFormat.KEY_FRAME_RATE, 30)));
        encoder = pictureEncoder(newWidth, newHeight, bits, rate);
        int light = number(pictureFormat, MediaFormat.KEY_COLOR_TRANSFER, 0);
        boolean bright = light == MediaFormat.COLOR_TRANSFER_ST2084
                || light == MediaFormat.COLOR_TRANSFER_HLG;
        // The decoder turns the colours of a bright picture itself: they are not read raw then.
        canvas = new Canvas(encoder.createInputSurface(), width, height, newWidth, newHeight,
                !bright);
        encoder.start();
        width = newWidth;
        height = newHeight;

        // Turned by the players, as before: not here too.
        pictureFormat.setInteger(MediaFormat.KEY_ROTATION, 0);
        if (bright && Build.VERSION.SDK_INT >= 31) {
            pictureFormat.setInteger(MediaFormat.KEY_COLOR_TRANSFER_REQUEST,
                    MediaFormat.COLOR_TRANSFER_SDR_VIDEO);
        }
        decoder = MediaCodec.createDecoderByType(pictureFormat.getString(MediaFormat.KEY_MIME));
        decoder.configure(pictureFormat, canvas.input, null, 0);
        decoder.start();

        if (soundBits > 0 && soundFormat != null) {
            audio = new Track();
            if (AAC.equals(soundFormat.getString(MediaFormat.KEY_MIME))) {
                audio.format = soundFormat;
                copy = ByteBuffer.allocateDirect(Math.max(64 * 1024,
                        number(soundFormat, MediaFormat.KEY_MAX_INPUT_SIZE, 0)));
            } else {
                openSound(soundBits);
            }
        }
        moved = System.nanoTime();
    }

    /** The first encoder that takes the size: the hardware's come first in the list. */
    private static MediaCodec pictureEncoder(int width, int height, int bits, int rate)
            throws Exception {
        MediaFormat format = MediaFormat.createVideoFormat(AVC, width, height);
        format.setInteger(MediaFormat.KEY_COLOR_FORMAT,
                MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
        format.setInteger(MediaFormat.KEY_BIT_RATE, bits);
        format.setInteger(MediaFormat.KEY_FRAME_RATE, rate);
        format.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2);
        // An encoder makes these numbers of what is drawn, whatever the size, and some then write
        // that a large picture has the others: said here, the file tells the truth.
        format.setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT601_PAL);
        format.setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED);
        format.setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO);
        Exception refused = null;
        for (MediaCodecInfo one : new MediaCodecList(MediaCodecList.REGULAR_CODECS)
                .getCodecInfos()) {
            boolean avc = false;
            for (String type : one.getSupportedTypes()) {
                avc |= type.equalsIgnoreCase(AVC);
            }
            if (!one.isEncoder() || !avc || !one.getCapabilitiesForType(AVC)
                    .getVideoCapabilities().isSizeSupported(width, height)) {
                continue;
            }
            MediaCodec codec = null;
            try {
                codec = MediaCodec.createByCodecName(one.getName());
                codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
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

    private void openSound(int bits) throws Exception {
        String mime = soundFormat.getString(MediaFormat.KEY_MIME);
        soundDecoder = MediaCodec.createDecoderByType(mime);
        soundDecoder.configure(soundFormat, null, null, 0);
        soundDecoder.start();
        heardAs(soundFormat);
        soundEncoder = MediaCodec.createEncoderByType(AAC);
        MediaFormat format = MediaFormat.createAudioFormat(AAC, soundRate,
                Math.min(2, soundChannels));
        format.setInteger(MediaFormat.KEY_AAC_PROFILE,
                MediaCodecInfo.CodecProfileLevel.AACObjectLC);
        format.setInteger(MediaFormat.KEY_BIT_RATE, bits);
        soundEncoder.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
        soundEncoder.start();
    }

    private void heardAs(MediaFormat format) {
        soundRate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE);
        soundChannels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT);
    }

    /** Goes a little further; true once the file is closed. */
    public boolean step() throws Exception {
        boolean worked = readPictures();
        worked |= drawPicture();
        worked |= drain(encoder, video);
        if (audio != null && !audio.ended) {
            worked |= copy != null ? copySound() : writeSound();
        }
        if (video.ended && (audio == null || audio.ended)) {
            if (!writing) {
                throw new IOException("there is no picture in it");
            }
            muxer.stop();
            writing = false;
            return true;
        }
        long now = System.nanoTime();
        if (worked) {
            moved = now;
        } else if (now - moved > PATIENCE) {
            throw new IOException("the device's decoder or encoder stopped answering");
        }
        return false;
    }

    private boolean readPictures() {
        boolean worked = false;
        while (!picturesRead) {
            int index = decoder.dequeueInputBuffer(0);
            if (index < 0) {
                break;
            }
            int size = pictures.readSampleData(decoder.getInputBuffer(index), 0);
            if (size < 0) {
                decoder.queueInputBuffer(index, 0, 0, 0, END);
                picturesRead = true;
            } else {
                decoder.queueInputBuffer(index, 0, size, pictures.getSampleTime(), 0);
                pictures.advance();
            }
            worked = true;
        }
        return worked;
    }

    private boolean drawPicture() throws Exception {
        if (picturesDrawn) {
            return false;
        }
        // Waits a little here: the whole step has nothing better to do than the next picture.
        int index = decoder.dequeueOutputBuffer(info, 5000);
        if (index == MediaCodec.INFO_TRY_AGAIN_LATER) {
            return false;
        }
        if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
            decoded = decoder.getOutputFormat();
            return true;
        }
        if (index < 0) {
            return true;
        }
        boolean shown = info.size > 0;
        long time = info.presentationTimeUs;
        boolean end = (info.flags & END) != 0;
        decoder.releaseOutputBuffer(index, shown);
        if (shown) {
            if (!coloured) {
                coloured = true;
                canvas.colours(colour(MediaFormat.KEY_COLOR_STANDARD),
                        colour(MediaFormat.KEY_COLOR_RANGE));
            }
            canvas.draw(time);
            at = Math.max(at, time);
        }
        if (end) {
            encoder.signalEndOfInputStream();
            picturesDrawn = true;
        }
        return true;
    }

    /** What the file says of its colours, or else the decoder; 0 when neither does. */
    private int colour(String key) {
        int said = number(pictureFormat, key, 0);
        return said != 0 || decoded == null ? said : number(decoded, key, 0);
    }

    /** Copies the sound up to where the pictures are, so that the file holds them side by side. */
    private boolean copySound() {
        boolean worked = false;
        while (writing && !audio.ended && (video.ended || audio.last < video.last + 500000)) {
            copy.clear();
            int size = sound.readSampleData(copy, 0);
            if (size < 0) {
                audio.ended = true;
            } else {
                copy.position(0);
                copy.limit(size);
                soundInfo.set(0, size, sound.getSampleTime(),
                        (sound.getSampleFlags() & MediaExtractor.SAMPLE_FLAG_SYNC) != 0
                                ? MediaCodec.BUFFER_FLAG_KEY_FRAME : 0);
                write(audio, copy, soundInfo);
                sound.advance();
            }
            worked = true;
        }
        return worked;
    }

    /** The sound decoded, then encoded: as far as both go without waiting. */
    private boolean writeSound() {
        boolean worked = false;
        if (!soundRead) {
            int index = soundDecoder.dequeueInputBuffer(0);
            if (index >= 0) {
                int size = sound.readSampleData(soundDecoder.getInputBuffer(index), 0);
                if (size < 0) {
                    soundDecoder.queueInputBuffer(index, 0, 0, 0, END);
                    soundRead = true;
                } else {
                    soundDecoder.queueInputBuffer(index, 0, size, sound.getSampleTime(), 0);
                    sound.advance();
                }
                worked = true;
            }
        }
        if (soundOut < 0 && !soundDecoded) {
            soundOut = soundDecoder.dequeueOutputBuffer(soundInfo, 0);
            if (soundOut == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                heardAs(soundDecoder.getOutputFormat());
            }
            worked |= soundOut != MediaCodec.INFO_TRY_AGAIN_LATER;
        }
        if (soundOut >= 0) {
            int index = soundEncoder.dequeueInputBuffer(0);
            if (index >= 0) {
                feedSound(index);
                worked = true;
            }
        }
        return worked | drain(soundEncoder, audio);
    }

    /** Gives the encoder what it takes of the decoded sound, in one voice or two. */
    private void feedSound(int index) {
        ShortBuffer to = soundEncoder.getInputBuffer(index).order(ByteOrder.nativeOrder())
                .asShortBuffer();
        ByteBuffer bytes = soundDecoder.getOutputBuffer(soundOut);
        bytes.position(soundInfo.offset);
        bytes.limit(soundInfo.offset + soundInfo.size);
        ShortBuffer heard = bytes.order(ByteOrder.nativeOrder()).asShortBuffer();
        int kept = Math.min(2, soundChannels);
        int moments = Math.min(heard.remaining() / soundChannels, to.remaining() / kept);
        for (int i = 0; i < moments; i++) {
            for (int c = 0; c < kept; c++) {
                to.put(heard.get(i * soundChannels + c));
            }
        }
        int read = moments * soundChannels * 2;
        boolean all = soundInfo.size - read < soundChannels * 2;
        boolean end = all && (soundInfo.flags & END) != 0;
        soundEncoder.queueInputBuffer(index, 0, moments * kept * 2,
                soundInfo.presentationTimeUs, end ? END : 0);
        if (all) {
            soundDecoder.releaseOutputBuffer(soundOut, false);
            soundOut = -1;
            soundDecoded = end;
        } else {
            soundInfo.set(soundInfo.offset + read, soundInfo.size - read,
                    soundInfo.presentationTimeUs + moments * 1000000L / soundRate,
                    soundInfo.flags);
        }
    }

    /** Writes what an encoder has ready. */
    private boolean drain(MediaCodec codec, Track track) {
        boolean worked = false;
        while (!track.ended) {
            int index = codec.dequeueOutputBuffer(info, 0);
            if (index == MediaCodec.INFO_TRY_AGAIN_LATER) {
                break;
            }
            worked = true;
            if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                track.format = codec.getOutputFormat();
                start();
            } else if (index >= 0) {
                // The encoder's settings are in its format already.
                if (info.size > 0 && (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) == 0) {
                    ByteBuffer data = codec.getOutputBuffer(index);
                    data.position(info.offset);
                    data.limit(info.offset + info.size);
                    write(track, data, info);
                }
                track.ended = (info.flags & END) != 0;
                codec.releaseOutputBuffer(index, false);
            }
        }
        return worked;
    }

    /** Opens the file once every track is known, and writes what came before. */
    private void start() {
        if (writing || video.format == null || (audio != null && audio.format == null)) {
            return;
        }
        video.index = muxer.addTrack(video.format);
        if (audio != null) {
            audio.index = muxer.addTrack(audio.format);
        }
        muxer.start();
        writing = true;
        for (Early one : early) {
            write(one.track, one.data, one.info);
        }
        early.clear();
    }

    private void write(Track track, ByteBuffer data, MediaCodec.BufferInfo of) {
        track.last = Math.max(track.last, of.presentationTimeUs);
        if (writing) {
            muxer.writeSampleData(track.index, data, of);
        } else {
            early.add(new Early(track, data, of));
        }
    }

    /** Lets everything go; the file is whole only if {@link #step} said so. */
    public void release() {
        for (MediaCodec codec : new MediaCodec[] {decoder, encoder, soundDecoder, soundEncoder}) {
            if (codec != null) {
                codec.release();
            }
        }
        decoder = encoder = soundDecoder = soundEncoder = null;
        if (canvas != null) {
            canvas.release();
            canvas = null;
        }
        if (muxer != null) {
            try {
                muxer.release();
            } catch (RuntimeException e) {
                // Nothing was written: there is no file to close.
            }
            muxer = null;
        }
        pictures.release();
        if (sound != null) {
            sound.release();
            sound = null;
        }
    }

    /** What the decoder draws into, drawn again at another size into the encoder. */
    private static final class Canvas implements SurfaceTexture.OnFrameAvailableListener {
        private static final int RECORDABLE = 0x3142;
        private static final String PLACE = "uniform mat4 turn;attribute vec4 at;"
                + "varying vec2 from;void main(){gl_Position=at;"
                + "from=(turn*vec4(at.xy*0.5+0.5,0.0,1.0)).xy;}";
        /** Four readings for a pixel: from a much larger picture, one would sparkle. */
        private static final String COLOR = "#extension GL_OES_EGL_image_external:require\n"
                + "precision highp float;varying vec2 from;uniform vec2 reach;"
                + "uniform samplerExternalOES film;vec4 read(float x,float y){"
                + "return texture2D(film,from+reach*vec2(x,y));}"
                + "void main(){gl_FragColor=vec4(((read(-0.25,-0.25)+read(0.25,-0.25)"
                + "+read(-0.25,0.25)+read(0.25,0.25))*0.25).rgb,1.0);}";

        /**
         * The same, from the numbers the film has: a graphics driver may take those of a large
         * picture for those of a small one, and every colour is then a little off.
         */
        private static final String RAW_PLACE = "#version 300 es\nuniform mat4 turn;in vec4 at;"
                + "out vec2 from;void main(){gl_Position=at;"
                + "from=(turn*vec4(at.xy*0.5+0.5,0.0,1.0)).xy;}";
        private static final String RAW_COLOR = "#version 300 es\n"
                + "#extension GL_EXT_YUV_target:require\n"
                + "precision highp float;in vec2 from;out vec4 color;uniform vec2 reach;"
                + "uniform __samplerExternal2DY2YEXT film;uniform mat3 colours;uniform vec3 none;"
                + "vec3 read(float x,float y){return texture(film,from+reach*vec2(x,y)).rgb;}"
                + "void main(){vec3 met=(read(-0.25,-0.25)+read(0.25,-0.25)"
                + "+read(-0.25,0.25)+read(0.25,0.25))*0.25;"
                + "color=vec4(clamp(colours*(met-none),0.0,1.0),1.0);}";

        final Surface input;
        private final boolean large;
        private boolean raw;
        private int program;
        private final SurfaceTexture texture;
        private final HandlerThread thread = new HandlerThread("frus-video-pictures");
        private final Surface output;
        private final float[] turn = new float[16];
        private final int turnAt;
        private EGLDisplay display = EGL14.EGL_NO_DISPLAY;
        private EGLContext context = EGL14.EGL_NO_CONTEXT;
        private EGLSurface surface = EGL14.EGL_NO_SURFACE;
        private boolean arrived;

        Canvas(Surface output, int fromWidth, int fromHeight, int width, int height,
                boolean plain) throws IOException {
            this.output = output;
            large = Math.max(fromWidth, fromHeight) > 1024
                    || Math.min(fromWidth, fromHeight) > 576;
            display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY);
            int[] version = new int[2];
            check(EGL14.eglInitialize(display, version, 0, version, 1));
            int[] wanted = {EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8,
                    EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_RENDERABLE_TYPE,
                    EGL14.EGL_OPENGL_ES2_BIT, RECORDABLE, 1, EGL14.EGL_NONE};
            EGLConfig[] configs = new EGLConfig[1];
            int[] count = new int[1];
            check(EGL14.eglChooseConfig(display, wanted, 0, configs, 0, 1, count, 0)
                    && count[0] > 0);
            for (int one = 3; one >= 2 && context.equals(EGL14.EGL_NO_CONTEXT); one--) {
                context = EGL14.eglCreateContext(display, configs[0], EGL14.EGL_NO_CONTEXT,
                        new int[] {EGL14.EGL_CONTEXT_CLIENT_VERSION, one, EGL14.EGL_NONE}, 0);
            }
            surface = EGL14.eglCreateWindowSurface(display, configs[0], output,
                    new int[] {EGL14.EGL_NONE}, 0);
            check(EGL14.eglMakeCurrent(display, surface, surface, context));

            String can = GLES20.glGetString(GLES20.GL_EXTENSIONS);
            if (plain && can != null && can.contains("GL_EXT_YUV_target")) {
                try {
                    program = program(RAW_PLACE, RAW_COLOR);
                    raw = true;
                } catch (IOException e) {
                    // It says it can and cannot: as without it.
                    program = 0;
                }
            }
            if (!raw) {
                program = program(PLACE, COLOR);
            }
            GLES20.glUseProgram(program);
            turnAt = GLES20.glGetUniformLocation(program, "turn");
            GLES20.glUniform2f(GLES20.glGetUniformLocation(program, "reach"),
                    1f / width, 1f / height);
            FloatBuffer corners = ByteBuffer.allocateDirect(32).order(ByteOrder.nativeOrder())
                    .asFloatBuffer();
            corners.put(new float[] {-1, -1, 1, -1, -1, 1, 1, 1}).position(0);
            int at = GLES20.glGetAttribLocation(program, "at");
            GLES20.glEnableVertexAttribArray(at);
            GLES20.glVertexAttribPointer(at, 2, GLES20.GL_FLOAT, false, 0, corners);
            GLES20.glViewport(0, 0, width, height);

            int[] name = new int[1];
            GLES20.glGenTextures(1, name, 0);
            int kind = GLES11Ext.GL_TEXTURE_EXTERNAL_OES;
            GLES20.glBindTexture(kind, name[0]);
            GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR);
            GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR);
            GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE);
            GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE);
            texture = new SurfaceTexture(name[0]);
            texture.setDefaultBufferSize(fromWidth, fromHeight);
            thread.start();
            texture.setOnFrameAvailableListener(this, new Handler(thread.getLooper()));
            input = new Surface(texture);
        }

        private static void check(boolean done) throws IOException {
            if (!done) {
                throw new IOException("the device's graphics refused ("
                        + Integer.toHexString(EGL14.eglGetError()) + ")");
            }
        }

        /**
         * How to read the film's numbers: the standard and the range as MediaFormat has them, 0
         * when nobody says. A large picture is then of high definition.
         */
        void colours(int standard, int range) {
            if (!raw) {
                return;
            }
            float red = 0.299f;
            float blue = 0.114f;
            if (standard == MediaFormat.COLOR_STANDARD_BT2020) {
                red = 0.2627f;
                blue = 0.0593f;
            } else if (standard == MediaFormat.COLOR_STANDARD_BT709 || (standard == 0 && large)) {
                red = 0.2126f;
                blue = 0.0722f;
            }
            float green = 1 - red - blue;
            boolean full = range == MediaFormat.COLOR_RANGE_FULL;
            float light = full ? 1 : 255f / 219;
            float tint = full ? 1 : 255f / 224;
            float[] to = {light, light, light,
                    0, -2 * blue * (1 - blue) / green * tint, 2 * (1 - blue) * tint,
                    2 * (1 - red) * tint, -2 * red * (1 - red) / green * tint, 0};
            GLES20.glUniformMatrix3fv(GLES20.glGetUniformLocation(program, "colours"), 1, false,
                    to, 0);
            GLES20.glUniform3f(GLES20.glGetUniformLocation(program, "none"),
                    full ? 0 : 16f / 255, 128f / 255, 128f / 255);
        }

        private static int program(String place, String colour) throws IOException {
            int program = GLES20.glCreateProgram();
            GLES20.glAttachShader(program, shader(GLES20.GL_VERTEX_SHADER, place));
            GLES20.glAttachShader(program, shader(GLES20.GL_FRAGMENT_SHADER, colour));
            GLES20.glLinkProgram(program);
            int[] made = new int[1];
            GLES20.glGetProgramiv(program, GLES20.GL_LINK_STATUS, made, 0);
            if (made[0] == 0) {
                throw new IOException(GLES20.glGetProgramInfoLog(program));
            }
            return program;
        }

        private static int shader(int kind, String text) throws IOException {
            int shader = GLES20.glCreateShader(kind);
            GLES20.glShaderSource(shader, text);
            GLES20.glCompileShader(shader);
            int[] made = new int[1];
            GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, made, 0);
            if (made[0] == 0) {
                throw new IOException(GLES20.glGetShaderInfoLog(shader));
            }
            return shader;
        }

        @Override
        public synchronized void onFrameAvailable(SurfaceTexture from) {
            arrived = true;
            notifyAll();
        }

        /** Draws the picture the decoder was just told to show. */
        void draw(long time) throws Exception {
            synchronized (this) {
                long until = System.nanoTime() + PATIENCE;
                while (!arrived) {
                    long left = (until - System.nanoTime()) / 1000000;
                    if (left <= 0) {
                        throw new IOException("the device's decoder gave no picture");
                    }
                    wait(left);
                }
                arrived = false;
            }
            texture.updateTexImage();
            texture.getTransformMatrix(turn);
            GLES20.glUniformMatrix4fv(turnAt, 1, false, turn, 0);
            GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4);
            EGLExt.eglPresentationTimeANDROID(display, surface, time * 1000);
            check(EGL14.eglSwapBuffers(display, surface));
        }

        void release() {
            input.release();
            texture.release();
            thread.quitSafely();
            // The thread is the native side's, and may belong to somebody else later.
            EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE,
                    EGL14.EGL_NO_CONTEXT);
            EGL14.eglDestroySurface(display, surface);
            EGL14.eglDestroyContext(display, context);
            EGL14.eglReleaseThread();
            output.release();
        }
    }
}
