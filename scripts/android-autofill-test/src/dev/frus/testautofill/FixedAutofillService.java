// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.testautofill;

import android.app.assist.AssistStructure;
import android.os.CancellationSignal;
import android.service.autofill.AutofillService;
import android.service.autofill.Dataset;
import android.service.autofill.FillCallback;
import android.service.autofill.FillContext;
import android.service.autofill.FillRequest;
import android.service.autofill.FillResponse;
import android.service.autofill.SaveCallback;
import android.service.autofill.SaveInfo;
import android.service.autofill.SaveRequest;
import android.util.Log;
import android.view.autofill.AutofillId;
import android.view.autofill.AutofillValue;
import android.widget.RemoteViews;

import java.util.ArrayList;
import java.util.List;

/**
 * An autofill service for testing only: it offers one made-up credential for every form that
 * has an account field or a password field, and says in logcat what it was shown and what it
 * decided. The services on real devices log nothing, so a missing offer cannot be told apart
 * from a policy; this one answers every question a test asks.
 *
 * It never logs a value, only hints, ids and decisions.
 */
public final class FixedAutofillService extends AutofillService {
    static final String TAG = "FrusTestAutofill";
    static final String ACCOUNT = "tester@example.com";
    static final String PASSWORD = "test-password-123";
    static final String CODE = "123456";

    /** One field the structure declared, with what it is for. */
    private static final class Field {
        final AutofillId id;
        final String hint;

        Field(AutofillId id, String hint) {
            this.id = id;
            this.hint = hint;
        }
    }

    @Override
    public void onFillRequest(FillRequest request, CancellationSignal cancel, FillCallback callback) {
        List<FillContext> contexts = request.getFillContexts();
        AssistStructure structure = contexts.get(contexts.size() - 1).getStructure();
        List<Field> fields = new ArrayList<>();
        for (int i = 0; i < structure.getWindowNodeCount(); i++) {
            collect(structure.getWindowNodeAt(i).getRootViewNode(), fields);
        }
        StringBuilder seen = new StringBuilder();
        for (Field field : fields) {
            seen.append(' ').append(field.hint);
        }
        Log.i(TAG, "fill request from " + structure.getActivityComponent().flattenToShortString()
                + ": " + fields.size() + " fields:" + seen);

        Dataset.Builder dataset = new Dataset.Builder();
        List<AutofillId> saved = new ArrayList<>();
        int filled = 0;
        int types = 0;
        for (Field field : fields) {
            String value = valueFor(field.hint);
            if (value == null) {
                continue;
            }
            RemoteViews presentation = new RemoteViews(getPackageName(), android.R.layout.simple_list_item_1);
            presentation.setTextViewText(android.R.id.text1,
                    field.hint.toLowerCase().contains("otp") ? "Test code" : "Test credential (" + ACCOUNT + ")");
            dataset.setValue(field.id, AutofillValue.forText(value), presentation);
            saved.add(field.id);
            filled++;
            types |= field.hint.toLowerCase().contains("password")
                    ? SaveInfo.SAVE_DATA_TYPE_PASSWORD
                    : SaveInfo.SAVE_DATA_TYPE_USERNAME;
        }
        if (filled == 0) {
            Log.i(TAG, "decision: no offer (no account, password or code field)");
            callback.onSuccess(null);
            return;
        }
        FillResponse response = new FillResponse.Builder()
                .addDataset(dataset.build())
                .setSaveInfo(new SaveInfo.Builder(types, saved.toArray(new AutofillId[0])).build())
                .build();
        Log.i(TAG, "decision: offer one dataset filling " + filled + " fields");
        callback.onSuccess(response);
    }

    @Override
    public void onSaveRequest(SaveRequest request, SaveCallback callback) {
        List<FillContext> contexts = request.getFillContexts();
        AssistStructure structure = contexts.get(contexts.size() - 1).getStructure();
        List<Field> fields = new ArrayList<>();
        for (int i = 0; i < structure.getWindowNodeCount(); i++) {
            collect(structure.getWindowNodeAt(i).getRootViewNode(), fields);
        }
        Log.i(TAG, "save request: " + fields.size() + " fields (values not logged)");
        callback.onSuccess();
    }

    /** The made-up value for a field meant for `hint`, or null for one this service leaves. */
    private static String valueFor(String hint) {
        String h = hint.toLowerCase();
        if (h.contains("password")) {
            return PASSWORD;
        }
        if (h.contains("otp")) {
            return CODE;
        }
        if (h.contains("username") || h.contains("email")) {
            return ACCOUNT;
        }
        return null;
    }

    /** Every node below `node`, virtual children included, that declares a hint. */
    private static void collect(AssistStructure.ViewNode node, List<Field> out) {
        String[] hints = node.getAutofillHints();
        if (hints != null && hints.length > 0 && node.getAutofillId() != null) {
            out.add(new Field(node.getAutofillId(), hints[0]));
        }
        for (int i = 0; i < node.getChildCount(); i++) {
            collect(node.getChildAt(i), out);
        }
    }
}
