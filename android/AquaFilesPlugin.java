package app.aquamarine.messenger;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.provider.DocumentsContract;
import androidx.activity.result.ActivityResult;
import app.tauri.annotation.ActivityCallback;
import app.tauri.annotation.Command;
import app.tauri.annotation.InvokeArg;
import app.tauri.annotation.TauriPlugin;
import app.tauri.plugin.Invoke;
import app.tauri.plugin.Plugin;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

@TauriPlugin
public final class AquaFilesPlugin extends Plugin {
    private final Activity activity;

    public AquaFilesPlugin(Activity activity) {
        super(activity);
        this.activity = activity;
    }

    private List<StorageVolume> volumes() {
        StorageManager storage = activity.getSystemService(StorageManager.class);
        return storage == null ? new ArrayList<>() : storage.getStorageVolumes();
    }

    private static boolean mounted(StorageVolume volume) {
        String state = volume.getState();
        return Environment.MEDIA_MOUNTED.equals(state) || Environment.MEDIA_MOUNTED_READ_ONLY.equals(state);
    }

    private static String key(StorageVolume volume) {
        return volume.isPrimary() ? "primary" : volume.getUuid();
    }

    @Command
    public void listVolumes(Invoke invoke) {
        List<Map<String, Object>> result = new ArrayList<>();
        for (StorageVolume volume : volumes()) {
            String id = key(volume);
            if (!mounted(volume) || id == null) continue;
            Map<String, Object> entry = new LinkedHashMap<>();
            entry.put("id", id);
            entry.put("label", volume.getDescription(activity));
            entry.put("primary", volume.isPrimary());
            result.add(entry);
        }
        invoke.resolveObject(result);
    }

    @InvokeArg
    public static final class PickOptions {
        public String location = "";
        public boolean audio;
    }

    @Command
    public void pickFiles(Invoke invoke) {
        try {
            PickOptions options = invoke.parseArgs(PickOptions.class);
            String id = options.location == null ? "" : options.location;
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .setType(options.audio ? "audio/*" : "*/*")
                .addCategory(Intent.CATEGORY_OPENABLE)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
            if (Build.VERSION.SDK_INT >= 26 && !id.isEmpty()) {
                Uri initial = initialLocation(id);
                if (initial != null) intent.putExtra(DocumentsContract.EXTRA_INITIAL_URI, initial);
            }
            startActivityForResult(invoke, intent, "picked");
        } catch (Exception e) {
            invoke.reject(e.getMessage(), "FILE_PICK_FAILED");
        }
    }

    private Uri initialLocation(String id) {
        for (StorageVolume volume : volumes()) {
            if (!mounted(volume) || !id.equals(key(volume))) continue;
            if (Build.VERSION.SDK_INT >= 29) {
                Uri initial = volume.createOpenDocumentTreeIntent()
                    .getParcelableExtra(DocumentsContract.EXTRA_INITIAL_URI);
                if (initial != null) return initial;
            }
            return DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", id + ":");
        }
        return null;
    }

    @ActivityCallback
    public void picked(Invoke invoke, ActivityResult result) {
        List<String> files = new ArrayList<>();
        Intent data = result.getData();
        if (result.getResultCode() == Activity.RESULT_OK && data != null) {
            ClipData selected = data.getClipData();
            if (selected != null) {
                for (int i = 0; i < selected.getItemCount(); i++) {
                    Uri uri = selected.getItemAt(i).getUri();
                    if (uri != null) files.add(uri.toString());
                }
            } else if (data.getData() != null) {
                files.add(data.getData().toString());
            }
        }
        invoke.resolveObject(files);
    }
}
