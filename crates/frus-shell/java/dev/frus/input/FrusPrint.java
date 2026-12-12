// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.input;

import android.app.Activity;
import android.content.Context;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.print.PageRange;
import android.print.PrintAttributes;
import android.print.PrintDocumentAdapter;
import android.print.PrintDocumentInfo;
import android.print.PrintJob;
import android.print.PrintJobInfo;
import android.print.PrintManager;
import android.util.Log;

import java.io.FileOutputStream;
import java.io.IOException;

/**
 * Printing (milestone 937): a PDF document handed to {@link PrintManager}, whose dialog
 * previews it and lets the person pick a printer, the pages and the copies, or save it as a
 * PDF. The system's print spooler picks out the pages chosen from the whole document written
 * here.
 *
 * <p>The outcome goes to {@link #nativePrinted} once the dialog finishes.
 */
public final class FrusPrint {
    private static final String TAG = "frus-print";

    /** What {@link #nativePrinted} reports. */
    static final int CANCELLED = 0;
    static final int SENT = 1;
    static final int FAILED = 2;

    /** How long the job's state is followed after the dialog finishes: 3 s at most. */
    private static final int FOLLOW_TRIES = 60;
    private static final int FOLLOW_EVERY_MS = 50;

    private FrusPrint() {}

    private static native void nativePrinted(int code, String why);

    /** Opens the print dialog for {@code pdf}, a whole PDF document, as the job {@code name}. */
    public static boolean print(final Activity activity, final String name, final byte[] pdf) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    PrintManager manager =
                            (PrintManager) activity.getSystemService(Context.PRINT_SERVICE);
                    if (manager == null) {
                        nativePrinted(FAILED, "the device has no print service");
                        return;
                    }
                    Adapter adapter = new Adapter(activity, name, pdf);
                    adapter.job = manager.print(name, adapter, null);
                } catch (RuntimeException e) {
                    Log.w(TAG, "print: " + e);
                    nativePrinted(FAILED, String.valueOf(e));
                }
            }
        });
        return true;
    }

    /** Hands the spooler the document as it is: its pages are already laid out. */
    static final class Adapter extends PrintDocumentAdapter {
        private final Activity activity;
        private final String name;
        private final byte[] pdf;
        private boolean laidOut;
        private boolean answered;
        private final Handler handler = new Handler(Looper.getMainLooper());
        PrintJob job;

        Adapter(Activity activity, String name, byte[] pdf) {
            this.activity = activity;
            this.name = name;
            this.pdf = pdf;
        }

        @Override
        public void onLayout(PrintAttributes oldAttributes, PrintAttributes newAttributes,
                CancellationSignal cancellation, LayoutResultCallback callback, Bundle extras) {
            if (cancellation.isCanceled()) {
                callback.onLayoutCancelled();
                return;
            }
            // The file name "Save as PDF" offers.
            String file = name.toLowerCase().endsWith(".pdf") ? name : name + ".pdf";
            PrintDocumentInfo info = new PrintDocumentInfo.Builder(file)
                    .setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT)
                    .setPageCount(PrintDocumentInfo.PAGE_COUNT_UNKNOWN)
                    .build();
            // The document does not change with the paper: only the first layout is new.
            callback.onLayoutFinished(info, !laidOut);
            laidOut = true;
        }

        @Override
        public void onWrite(PageRange[] pages, final ParcelFileDescriptor destination,
                final CancellationSignal cancellation, final WriteResultCallback callback) {
            new Thread(new Runnable() {
                @Override
                public void run() {
                    final String failure = write(destination, cancellation);
                    activity.runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            if (cancellation.isCanceled()) {
                                callback.onWriteCancelled();
                            } else if (failure != null) {
                                callback.onWriteFailed(failure);
                            } else {
                                callback.onWriteFinished(new PageRange[] {PageRange.ALL_PAGES});
                            }
                        }
                    });
                }
            }, "frus-print").start();
        }

        /** Writes the document to the spooler's file; answers why it failed, or null. */
        private String write(ParcelFileDescriptor destination, CancellationSignal cancellation) {
            // Not closed: the descriptor is the spooler's, and closes with it.
            FileOutputStream out = new FileOutputStream(destination.getFileDescriptor());
            try {
                int chunk = 64 * 1024;
                for (int at = 0; at < pdf.length; at += chunk) {
                    if (cancellation.isCanceled()) {
                        return null;
                    }
                    out.write(pdf, at, Math.min(chunk, pdf.length - at));
                }
                out.flush();
                return null;
            } catch (IOException e) {
                Log.w(TAG, "write: " + e);
                return String.valueOf(e);
            }
        }

        @Override
        public void onFinish() {
            if (answered) {
                return;
            }
            answered = true;
            follow(0);
        }

        /**
         * Answers once the job's state says what the person did. The dialog finishes the
         * adapter before it sets that state (queued for a printer, completed for "Save as PDF",
         * cancelled), so the state is read again for a moment while it is still only created.
         */
        private void follow(final int tries) {
            int state = job == null ? -1 : job.getInfo().getState();
            if (state == PrintJobInfo.STATE_CREATED && tries < FOLLOW_TRIES) {
                handler.postDelayed(new Runnable() {
                    @Override
                    public void run() {
                        follow(tries + 1);
                    }
                }, FOLLOW_EVERY_MS);
                return;
            }
            Log.d(TAG, "finished, job state " + state + " after " + tries + " looks");
            switch (state) {
                case PrintJobInfo.STATE_QUEUED:
                case PrintJobInfo.STATE_STARTED:
                case PrintJobInfo.STATE_BLOCKED:
                case PrintJobInfo.STATE_COMPLETED:
                    nativePrinted(SENT, null);
                    break;
                case PrintJobInfo.STATE_FAILED:
                    nativePrinted(FAILED, "the print job failed");
                    break;
                default:
                    nativePrinted(CANCELLED, null);
            }
        }
    }
}
