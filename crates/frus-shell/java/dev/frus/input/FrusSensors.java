package dev.frus.input;

import android.app.Activity;
import android.content.Context;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Log;
import android.util.LongSparseArray;

/**
 * The device's motion sensors (milestone 901): the platform's {@code SensorManager}, each watch
 * a listener of its own, every reading handed to the native side as it comes.
 *
 * <p>A pipe, not a policy: the native side picks the sensor and the pace and keeps the
 * readings. The listeners run on a thread of their own, never the UI thread, so a busy
 * interface delays no reading and a fast sensor does not load the interface.
 *
 * <p>Kinds: 0 accelerometer, 1 linear acceleration (gravity taken out), 2 gyroscope,
 * 3 magnetic field, 4 pressure, 5 step counter (milestone 951).
 */
public final class FrusSensors {
    private static final String TAG = "frus-sensors";

    private static HandlerThread thread;
    private static Handler handler;
    private static final LongSparseArray<SensorEventListener> LISTENERS =
            new LongSparseArray<>();

    private FrusSensors() {}

    /** Each reading of the watch {@code id}: x, y, z, and the time in nanoseconds. */
    static native void nativeReading(long id, float x, float y, float z, long nanos);

    private static int type(int kind) {
        switch (kind) {
            case 0:
                return Sensor.TYPE_ACCELEROMETER;
            case 1:
                return Sensor.TYPE_LINEAR_ACCELERATION;
            case 2:
                return Sensor.TYPE_GYROSCOPE;
            case 3:
                return Sensor.TYPE_MAGNETIC_FIELD;
            case 4:
                return Sensor.TYPE_PRESSURE;
            case 5:
                return Sensor.TYPE_STEP_COUNTER;
            case 6:
                return Sensor.TYPE_HEART_RATE;
            default:
                return -1;
        }
    }

    private static Sensor sensor(Activity activity, int kind) {
        SensorManager manager =
                (SensorManager) activity.getSystemService(Context.SENSOR_SERVICE);
        int type = type(kind);
        return manager == null || type < 0 ? null : manager.getDefaultSensor(type);
    }

    /** Whether the device has the sensor. */
    public static boolean available(Activity activity, int kind) {
        return sensor(activity, kind) != null;
    }

    private static synchronized Handler handler() {
        if (handler == null) {
            thread = new HandlerThread("frus-sensors");
            thread.start();
            handler = new Handler(thread.getLooper());
        }
        return handler;
    }

    /**
     * Starts the watch {@code id} on the sensor, a reading every {@code periodUs} microseconds
     * (the system may send them faster or slower). Returns whether the sensor is there.
     */
    public static boolean start(Activity activity, final long id, int kind, int periodUs) {
        SensorManager manager =
                (SensorManager) activity.getSystemService(Context.SENSOR_SERVICE);
        Sensor sensor = sensor(activity, kind);
        if (manager == null || sensor == null) {
            return false;
        }
        SensorEventListener listener = new SensorEventListener() {
            @Override
            public void onSensorChanged(SensorEvent event) {
                // A heart rate monitor off the skin reports a rate it did not measure.
                if (event.sensor.getType() == Sensor.TYPE_HEART_RATE
                        && event.accuracy == SensorManager.SENSOR_STATUS_NO_CONTACT) {
                    return;
                }
                float[] v = event.values;
                nativeReading(id, v[0], v.length > 1 ? v[1] : 0f, v.length > 2 ? v[2] : 0f,
                        event.timestamp);
            }

            @Override
            public void onAccuracyChanged(Sensor sensor, int accuracy) {}
        };
        synchronized (LISTENERS) {
            LISTENERS.put(id, listener);
        }
        if (!manager.registerListener(listener, sensor, periodUs, handler())) {
            synchronized (LISTENERS) {
                LISTENERS.remove(id);
            }
            Log.w(TAG, "registerListener refused " + sensor.getName());
            return false;
        }
        return true;
    }

    /** Stops the watch {@code id}. */
    public static void stop(Activity activity, long id) {
        SensorEventListener listener;
        synchronized (LISTENERS) {
            listener = LISTENERS.get(id);
            LISTENERS.remove(id);
        }
        SensorManager manager =
                (SensorManager) activity.getSystemService(Context.SENSOR_SERVICE);
        if (listener != null && manager != null) {
            manager.unregisterListener(listener);
        }
    }
}
