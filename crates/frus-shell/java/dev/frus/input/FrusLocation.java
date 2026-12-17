package dev.frus.input;

import android.app.Activity;
import android.content.Context;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Looper;
import android.util.Log;

/**
 * Where the device is (audit T-30): the platform's location providers, listened to on the Java
 * UI thread, with the latest fix kept for the native side to read.
 *
 * <p>A pipe, not a policy. The Rust side decides when to start and stop listening and how long
 * to wait; this only keeps the freshest fix. It listens to <b>every</b> enabled provider at once
 * — the satellite one for precision, the network one for a quick answer indoors, where the
 * satellites are not seen — and keeps whichever reports last.
 *
 * <p>A fix crosses as a {@code double[]}: latitude, longitude, accuracy (m), altitude (m),
 * speed (m/s), bearing (degrees), time (ms since the epoch), then three flags (1 or 0) saying
 * whether the altitude, the speed and the bearing are known.
 */
public final class FrusLocation {
    private static final String TAG = "frus-location";

    private static volatile double[] latest;
    private static LocationListener listener;

    private FrusLocation() {}

    private static LocationManager manager(Activity activity) {
        return (LocationManager) activity.getSystemService(Context.LOCATION_SERVICE);
    }

    /** Whether the person has the device's location turned on at all. */
    public static boolean enabled(Activity activity) {
        LocationManager lm = manager(activity);
        if (lm == null) {
            return false;
        }
        if (Build.VERSION.SDK_INT >= 28) {
            return lm.isLocationEnabled();
        }
        return lm.isProviderEnabled(LocationManager.GPS_PROVIDER)
                || lm.isProviderEnabled(LocationManager.NETWORK_PROVIDER);
    }

    static double[] encode(Location l) {
        return new double[] {
            l.getLatitude(), l.getLongitude(), l.getAccuracy(), l.getAltitude(), l.getSpeed(),
            l.getBearing(), (double) l.getTime(), l.hasAltitude() ? 1 : 0, l.hasSpeed() ? 1 : 0,
            l.hasBearing() ? 1 : 0,
        };
    }

    /**
     * Starts listening on every enabled provider, forgetting any fix kept before so that the
     * next one read is fresh. Returns whether it could start (a provider to listen to, and the
     * permission to). The requests are made on the UI thread, whose looper delivers the fixes.
     */
    public static boolean start(final Activity activity) {
        final LocationManager lm = manager(activity);
        if (lm == null) {
            return false;
        }
        latest = null;
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (listener != null) {
                    return;
                }
                listener = new LocationListener() {
                    @Override
                    public void onLocationChanged(Location location) {
                        latest = encode(location);
                    }

                    @Override
                    public void onStatusChanged(String provider, int status, Bundle extras) {}

                    @Override
                    public void onProviderEnabled(String provider) {}

                    @Override
                    public void onProviderDisabled(String provider) {}
                };
                for (String provider : new String[] {
                    LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER,
                }) {
                    try {
                        if (lm.isProviderEnabled(provider)) {
                            lm.requestLocationUpdates(provider, 1000L, 0f, listener,
                                    Looper.getMainLooper());
                        }
                    } catch (SecurityException | IllegalArgumentException e) {
                        Log.w(TAG, "requestLocationUpdates(" + provider + "): " + e);
                    }
                }
            }
        });
        return true;
    }

    /** Stops listening. */
    public static void stop(final Activity activity) {
        final LocationManager lm = manager(activity);
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (listener != null && lm != null) {
                    lm.removeUpdates(listener);
                }
                listener = null;
            }
        });
    }

    /** The freshest fix heard since the last {@link #start}, or null. */
    public static double[] latest() {
        return latest;
    }

    /** The newest fix any provider still holds from before, without waiting; null if none. */
    public static double[] lastKnown(Activity activity) {
        LocationManager lm = manager(activity);
        if (lm == null) {
            return null;
        }
        Location best = null;
        for (String provider : lm.getProviders(true)) {
            try {
                Location l = lm.getLastKnownLocation(provider);
                if (l != null && (best == null || l.getTime() > best.getTime())) {
                    best = l;
                }
            } catch (SecurityException e) {
                Log.w(TAG, "getLastKnownLocation(" + provider + "): " + e);
            }
        }
        return best == null ? null : encode(best);
    }
}
