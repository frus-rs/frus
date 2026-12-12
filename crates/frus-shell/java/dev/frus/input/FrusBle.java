// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.input;

import android.app.Activity;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.bluetooth.BluetoothStatusCodes;
import android.bluetooth.le.BluetoothLeScanner;
import android.bluetooth.le.ScanCallback;
import android.bluetooth.le.ScanFilter;
import android.bluetooth.le.ScanRecord;
import android.bluetooth.le.ScanResult;
import android.bluetooth.le.ScanSettings;
import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.ParcelUuid;
import android.util.Log;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * Bluetooth Low Energy (milestone 941): scans, each result handed to {@link #nativeAdvertisement}
 * with its raw advertising data, and GATT connections, whose operations run one after another
 * (Android refuses a second while one is under way) and answer through {@link #nativeDone}.
 *
 * <p>Every id comes from frus: a scan's, a connection's, an operation's. An operation id of 0
 * means nobody waits for the answer.
 */
public final class FrusBle {
    private static final String TAG = "frus-ble";

    /** The client characteristic configuration descriptor, which turns notifications on. */
    private static final UUID CCCD = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb");

    /** What {@link #startScan} and {@link #connect} answer. */
    static final int STARTED = 0;
    static final int NO_BLUETOOTH = 1;
    static final int SWITCHED_OFF = 2;
    static final int REFUSED = 3;
    static final int FAILED_TO_START = 4;
    static final int BAD_ADDRESS = 5;

    /** What {@link #nativeConnection} reports. */
    static final int CLOSED = 0;
    static final int READY = 1;

    /** What {@link #nativeDone} reports; GATT_STATUS comes with the status. */
    static final int DONE = 0;
    static final int NO_SERVICE = 1;
    static final int NO_CHARACTERISTIC = 2;
    static final int NOT_PERMITTED = 3;
    static final int GATT_STATUS = 4;
    static final int NOT_STARTED = 5;

    /** The kinds of operation {@link #enqueue} takes. */
    static final int READ = 0;
    static final int WRITE = 1;
    static final int FOLLOW = 2;

    private static final Map<Long, ScanCallback> scans = new HashMap<>();
    private static final Map<Long, Link> links = new HashMap<>();

    private FrusBle() {}

    /** A scan result: the scan, the device's address, a name, the signal, the raw data. */
    static native void nativeAdvertisement(long scan, String address, String name, int rssi,
            byte[] record);

    /** The scan stopped on its own, with ScanCallback's error code. */
    static native void nativeScanFailed(long scan, int code);

    /** A connection is ready (its services discovered), or closed with a GATT status. */
    static native void nativeConnection(long link, int state, int status);

    /** An operation's answer: one of the codes above, the GATT status, the value read. */
    static native void nativeDone(long link, long op, int code, int status, byte[] value);

    /** A followed characteristic's new value. */
    static native void nativeChanged(long link, String service, String characteristic,
            byte[] value);

    private static BluetoothAdapter adapter(Context context) {
        BluetoothManager manager =
                (BluetoothManager) context.getSystemService(Context.BLUETOOTH_SERVICE);
        return manager == null ? null : manager.getAdapter();
    }

    /** -1: no Bluetooth Low Energy; 0: switched off; 1: on; -3: the manifest lacks BLUETOOTH. */
    public static int state(Activity activity) {
        if (!activity.getPackageManager().hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)) {
            return -1;
        }
        BluetoothAdapter adapter = adapter(activity);
        if (adapter == null) {
            return -1;
        }
        try {
            return adapter.isEnabled() ? 1 : 0;
        } catch (SecurityException e) {
            Log.w(TAG, "Bluetooth's state is refused: " + e);
            return -3;
        }
    }

    /** Starts scan {@code id}, keeping the devices offering any of {@code services}. */
    public static int startScan(Activity activity, final long id, String[] services) {
        BluetoothAdapter adapter = adapter(activity);
        if (adapter == null) {
            return NO_BLUETOOTH;
        }
        try {
            if (!adapter.isEnabled()) {
                return SWITCHED_OFF;
            }
            BluetoothLeScanner scanner = adapter.getBluetoothLeScanner();
            if (scanner == null) {
                return SWITCHED_OFF;
            }
            List<ScanFilter> filters = new ArrayList<>();
            for (String service : services) {
                filters.add(new ScanFilter.Builder()
                        .setServiceUuid(ParcelUuid.fromString(service)).build());
            }
            ScanSettings settings = new ScanSettings.Builder()
                    .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build();
            ScanCallback callback = new ScanCallback() {
                @Override
                public void onScanResult(int type, ScanResult result) {
                    report(id, result);
                }

                @Override
                public void onBatchScanResults(List<ScanResult> results) {
                    for (ScanResult result : results) {
                        report(id, result);
                    }
                }

                @Override
                public void onScanFailed(int code) {
                    synchronized (scans) {
                        scans.remove(id);
                    }
                    try {
                        nativeScanFailed(id, code);
                    } catch (UnsatisfiedLinkError e) {
                        Log.w(TAG, "frus is not listening: " + e);
                    }
                }
            };
            synchronized (scans) {
                scans.put(id, callback);
            }
            scanner.startScan(filters.isEmpty() ? null : filters, settings, callback);
            return STARTED;
        } catch (SecurityException e) {
            Log.w(TAG, "scanning refused: " + e);
            forget(id);
            return REFUSED;
        } catch (RuntimeException e) {
            Log.w(TAG, "scanning failed: " + e);
            forget(id);
            return FAILED_TO_START;
        }
    }

    private static void forget(long scan) {
        synchronized (scans) {
            scans.remove(scan);
        }
    }

    private static void report(long scan, ScanResult result) {
        ScanRecord record = result.getScanRecord();
        String name = record == null ? null : record.getDeviceName();
        if (name == null) {
            try {
                name = result.getDevice().getName();
            } catch (SecurityException e) {
                // Without BLUETOOTH_CONNECT only the advertised name is known.
            }
        }
        byte[] bytes = record == null ? null : record.getBytes();
        try {
            nativeAdvertisement(scan, result.getDevice().getAddress(), name, result.getRssi(),
                    bytes);
        } catch (UnsatisfiedLinkError e) {
            Log.w(TAG, "frus is not listening: " + e);
        }
    }

    /** Stops scan {@code id}; nothing if it stopped already. */
    public static void stopScan(Activity activity, long id) {
        ScanCallback callback;
        synchronized (scans) {
            callback = scans.remove(id);
        }
        if (callback == null) {
            return;
        }
        BluetoothAdapter adapter = adapter(activity);
        try {
            BluetoothLeScanner scanner = adapter == null ? null : adapter.getBluetoothLeScanner();
            if (scanner != null) {
                scanner.stopScan(callback);
            }
        } catch (RuntimeException e) {
            // Switched off meanwhile, or refused: the scan is over either way.
            Log.w(TAG, "stopping a scan: " + e);
        }
    }

    /** Opens connection {@code id} to the device at {@code address}. */
    public static int connect(Activity activity, long id, String address) {
        BluetoothAdapter adapter = adapter(activity);
        if (adapter == null) {
            return NO_BLUETOOTH;
        }
        try {
            if (!adapter.isEnabled()) {
                return SWITCHED_OFF;
            }
            BluetoothDevice device = adapter.getRemoteDevice(address);
            Link link = new Link(id);
            synchronized (links) {
                links.put(id, link);
            }
            BluetoothGatt gatt =
                    device.connectGatt(activity, false, link, BluetoothDevice.TRANSPORT_LE);
            if (gatt == null) {
                synchronized (links) {
                    links.remove(id);
                }
                return FAILED_TO_START;
            }
            link.attach(gatt);
            return STARTED;
        } catch (IllegalArgumentException e) {
            return BAD_ADDRESS;
        } catch (SecurityException e) {
            Log.w(TAG, "connecting refused: " + e);
            synchronized (links) {
                links.remove(id);
            }
            return REFUSED;
        } catch (RuntimeException e) {
            Log.w(TAG, "connecting failed: " + e);
            synchronized (links) {
                links.remove(id);
            }
            return FAILED_TO_START;
        }
    }

    /** Closes connection {@code id}, reporting nothing. */
    public static void disconnect(long id) {
        Link link;
        synchronized (links) {
            link = links.remove(id);
        }
        if (link != null) {
            link.shut();
        }
    }

    /**
     * The services of connection {@code id}, one per line: the service's UUID, then each
     * characteristic as {@code uuid/properties}, separated by spaces. Null when not connected.
     */
    public static String services(long id) {
        Link link;
        synchronized (links) {
            link = links.get(id);
        }
        return link == null ? null : link.services();
    }

    /**
     * Queues an operation on connection {@code id}: a READ, a WRITE of {@code value} ({@code
     * flag}: with a response) or a FOLLOW ({@code flag}: on). False when not connected.
     */
    public static boolean enqueue(long id, long op, int kind, String service,
            String characteristic, byte[] value, boolean flag) {
        Link link;
        synchronized (links) {
            link = links.get(id);
        }
        if (link == null) {
            return false;
        }
        Op operation = new Op();
        operation.op = op;
        operation.kind = kind;
        operation.service = UUID.fromString(service);
        operation.characteristic = UUID.fromString(characteristic);
        operation.value = value;
        operation.flag = flag;
        return link.enqueue(operation);
    }

    private static final class Op {
        long op;
        int kind;
        UUID service;
        UUID characteristic;
        byte[] value;
        boolean flag;
        /** The GATT status, when starting failed with one. */
        int status;
    }

    /** One connection: its GATT client, and its operations one after another. */
    private static final class Link extends BluetoothGattCallback {
        private final long id;
        private BluetoothGatt gatt;
        private boolean closed;
        private final ArrayDeque<Op> queue = new ArrayDeque<>();
        private Op current;

        Link(long id) {
            this.id = id;
        }

        synchronized void attach(BluetoothGatt gatt) {
            if (this.gatt == null) {
                this.gatt = gatt;
            }
        }

        /** Closed by frus: nothing reported. */
        void shut() {
            BluetoothGatt held;
            synchronized (this) {
                closed = true;
                queue.clear();
                current = null;
                held = gatt;
            }
            if (held != null) {
                try {
                    held.disconnect();
                    held.close();
                } catch (SecurityException e) {
                    Log.w(TAG, "closing a connection: " + e);
                }
            }
        }

        /** Closed by the device, the system or a failure: reported once. */
        private void lost(int status) {
            BluetoothGatt held;
            synchronized (this) {
                if (closed) {
                    return;
                }
                closed = true;
                queue.clear();
                current = null;
                held = gatt;
            }
            synchronized (links) {
                links.remove(id);
            }
            if (held != null) {
                try {
                    held.close();
                } catch (SecurityException e) {
                    Log.w(TAG, "closing a connection: " + e);
                }
            }
            try {
                nativeConnection(id, CLOSED, status);
            } catch (UnsatisfiedLinkError e) {
                Log.w(TAG, "frus is not listening: " + e);
            }
        }

        synchronized String services() {
            if (closed || gatt == null) {
                return null;
            }
            StringBuilder out = new StringBuilder();
            for (BluetoothGattService service : gatt.getServices()) {
                if (out.length() > 0) {
                    out.append('\n');
                }
                out.append(service.getUuid());
                for (BluetoothGattCharacteristic c : service.getCharacteristics()) {
                    out.append(' ').append(c.getUuid()).append('/').append(c.getProperties());
                }
            }
            return out.toString();
        }

        boolean enqueue(Op operation) {
            synchronized (this) {
                if (closed) {
                    return false;
                }
                queue.add(operation);
            }
            next();
            return true;
        }

        /** Starts the next operation when none is under way, answering those that cannot. */
        private void next() {
            while (true) {
                Op operation;
                int code;
                synchronized (this) {
                    if (closed || current != null || queue.isEmpty()) {
                        return;
                    }
                    operation = queue.poll();
                    try {
                        code = begin(operation);
                    } catch (SecurityException e) {
                        Log.w(TAG, "an operation refused: " + e);
                        code = NOT_STARTED;
                    } catch (RuntimeException e) {
                        Log.w(TAG, "an operation failed: " + e);
                        code = NOT_STARTED;
                    }
                    if (code == -1) {
                        current = operation;
                        return;
                    }
                }
                done(operation, code, operation.status, null);
            }
        }

        /** Starts {@code o}: -1 when its answer will come by a callback, else its code. */
        private int begin(Op o) {
            BluetoothGattService service = gatt.getService(o.service);
            if (service == null) {
                return NO_SERVICE;
            }
            BluetoothGattCharacteristic c = service.getCharacteristic(o.characteristic);
            if (c == null) {
                return NO_CHARACTERISTIC;
            }
            int properties = c.getProperties();
            o.status = -1;
            switch (o.kind) {
                case READ:
                    if ((properties & BluetoothGattCharacteristic.PROPERTY_READ) == 0) {
                        return NOT_PERMITTED;
                    }
                    return gatt.readCharacteristic(c) ? -1 : NOT_STARTED;
                case WRITE: {
                    int needed = o.flag ? BluetoothGattCharacteristic.PROPERTY_WRITE
                            : BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE;
                    if ((properties & needed) == 0) {
                        return NOT_PERMITTED;
                    }
                    int type = o.flag ? BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
                            : BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE;
                    if (Build.VERSION.SDK_INT >= 33) {
                        int status = gatt.writeCharacteristic(c, o.value, type);
                        o.status = status;
                        return status == BluetoothStatusCodes.SUCCESS ? -1 : NOT_STARTED;
                    }
                    c.setWriteType(type);
                    c.setValue(o.value);
                    return gatt.writeCharacteristic(c) ? -1 : NOT_STARTED;
                }
                case FOLLOW: {
                    boolean notify =
                            (properties & BluetoothGattCharacteristic.PROPERTY_NOTIFY) != 0;
                    boolean indicate =
                            (properties & BluetoothGattCharacteristic.PROPERTY_INDICATE) != 0;
                    if (o.flag && !notify && !indicate) {
                        return NOT_PERMITTED;
                    }
                    if (!gatt.setCharacteristicNotification(c, o.flag)) {
                        return NOT_STARTED;
                    }
                    BluetoothGattDescriptor d = c.getDescriptor(CCCD);
                    if (d == null) {
                        // A device that notifies without the descriptor: nothing to write.
                        return DONE;
                    }
                    byte[] value = !o.flag ? BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE
                            : notify ? BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
                            : BluetoothGattDescriptor.ENABLE_INDICATION_VALUE;
                    if (Build.VERSION.SDK_INT >= 33) {
                        int status = gatt.writeDescriptor(d, value);
                        o.status = status;
                        return status == BluetoothStatusCodes.SUCCESS ? -1 : NOT_STARTED;
                    }
                    d.setValue(value);
                    return gatt.writeDescriptor(d) ? -1 : NOT_STARTED;
                }
                default:
                    return NOT_STARTED;
            }
        }

        private void done(Op o, int code, int status, byte[] value) {
            if (o.op == 0) {
                return;
            }
            try {
                nativeDone(id, o.op, code, status, value);
            } catch (UnsatisfiedLinkError e) {
                Log.w(TAG, "frus is not listening: " + e);
            }
        }

        /** The operation under way answered. */
        private void finish(int status, byte[] value) {
            Op o;
            synchronized (this) {
                o = current;
                current = null;
            }
            if (o != null) {
                done(o, status == BluetoothGatt.GATT_SUCCESS ? DONE : GATT_STATUS, status,
                        value);
            }
            next();
        }

        private void changed(BluetoothGattCharacteristic c, byte[] value) {
            try {
                nativeChanged(id, c.getService().getUuid().toString(), c.getUuid().toString(),
                        value);
            } catch (UnsatisfiedLinkError e) {
                Log.w(TAG, "frus is not listening: " + e);
            }
        }

        @Override
        public void onConnectionStateChange(BluetoothGatt g, int status, int state) {
            attach(g);
            if (status == BluetoothGatt.GATT_SUCCESS
                    && state == BluetoothProfile.STATE_CONNECTED) {
                boolean started;
                try {
                    started = g.discoverServices();
                } catch (SecurityException e) {
                    started = false;
                }
                if (!started) {
                    lost(-1);
                }
            } else if (state == BluetoothProfile.STATE_DISCONNECTED
                    || status != BluetoothGatt.GATT_SUCCESS) {
                lost(status);
            }
        }

        @Override
        public void onServicesDiscovered(BluetoothGatt g, int status) {
            if (status != BluetoothGatt.GATT_SUCCESS) {
                lost(status == 0 ? -1 : status);
                return;
            }
            synchronized (this) {
                if (closed) {
                    return;
                }
            }
            try {
                nativeConnection(id, READY, 0);
            } catch (UnsatisfiedLinkError e) {
                Log.w(TAG, "frus is not listening: " + e);
            }
        }

        // Android 13 and later: the value comes as an argument.
        @Override
        public void onCharacteristicRead(BluetoothGatt g, BluetoothGattCharacteristic c,
                byte[] value, int status) {
            finish(status, value);
        }

        // Before Android 13: the value is the characteristic's.
        @Override
        @SuppressWarnings("deprecation")
        public void onCharacteristicRead(BluetoothGatt g, BluetoothGattCharacteristic c,
                int status) {
            finish(status, c.getValue());
        }

        @Override
        public void onCharacteristicWrite(BluetoothGatt g, BluetoothGattCharacteristic c,
                int status) {
            finish(status, null);
        }

        @Override
        public void onDescriptorWrite(BluetoothGatt g, BluetoothGattDescriptor d, int status) {
            finish(status, null);
        }

        @Override
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c,
                byte[] value) {
            changed(c, value);
        }

        @Override
        @SuppressWarnings("deprecation")
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c) {
            changed(c, c.getValue());
        }
    }
}
