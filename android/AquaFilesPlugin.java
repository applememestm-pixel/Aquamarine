package app.aquamarine.messenger;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.media.MediaCodec;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import android.media.MediaMuxer;
import java.nio.ByteBuffer;
import android.os.Build;
import android.os.Environment;
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.provider.DocumentsContract;
import androidx.activity.result.ActivityResult;
import app.tauri.annotation.ActivityCallback;
import app.tauri.annotation.Command;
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

    // Only fixed manifest aliases may change the application drawer icon.
    // The arbitrary custom picture requests a separate OS-confirmed home shortcut.
    @Command
    public void applyLauncherIcon(Invoke invoke) {
        final org.json.JSONObject args = invoke.getArgs();
        final String mode = args.optString("mode", "");
        final boolean pin = args.optBoolean("pin", false);
        activity.runOnUiThread(() -> {
            try {
                String status;
                if ("custom".equals(mode)) {
                    if (!pin) { status = "custom-shortcut-only"; }
                    else if (Build.VERSION.SDK_INT < 26) { status = "in-app-only"; }
                    else {
                        android.content.pm.ShortcutManager manager = activity.getSystemService(android.content.pm.ShortcutManager.class);
                        if (manager == null || !manager.isRequestPinShortcutSupported()) { status = "in-app-only"; }
                        else {
                            String value = args.optString("png", "");
                            if (value.isEmpty() || value.length() > 2700000) throw new IllegalArgumentException("invalid icon image");
                            byte[] bytes = android.util.Base64.decode(value, android.util.Base64.DEFAULT);
                            android.graphics.BitmapFactory.Options bounds = new android.graphics.BitmapFactory.Options(); bounds.inJustDecodeBounds = true;
                            android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.length, bounds);
                            if (bounds.outWidth != 256 || bounds.outHeight != 256 || !"image/png".equals(bounds.outMimeType)) throw new IllegalArgumentException("invalid 256px PNG");
                            android.graphics.Bitmap bitmap = android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.length);
                            if (bitmap == null) throw new IllegalArgumentException("invalid icon bitmap");
                            android.content.Intent open = new android.content.Intent(activity, MainActivity.class).setAction(android.content.Intent.ACTION_MAIN).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK);
                            android.content.pm.ShortcutInfo shortcut = new android.content.pm.ShortcutInfo.Builder(activity, "aquamarine-custom-icon")
                                .setShortLabel("Aquamarine").setIcon(android.graphics.drawable.Icon.createWithBitmap(bitmap)).setIntent(open).build();
                            boolean exists = false;
                            for (android.content.pm.ShortcutInfo old : manager.getPinnedShortcuts()) if (old.getId().equals(shortcut.getId())) exists = true;
                            if (exists) status = manager.updateShortcuts(java.util.Collections.singletonList(shortcut)) ? "custom-shortcut-updated" : "in-app-only";
                            else status = manager.requestPinShortcut(shortcut, null) ? "custom-shortcut-requested" : "in-app-only";
                        }
                    }
                } else {
                    String[] names = {"Default", "Pearl", "Tide", "Crystal", "Bubbles"};
                    int which = -1;
                    for (int i=0;i<names.length;i++) if (names[i].toLowerCase(java.util.Locale.ROOT).equals(mode)) which=i;
                    if (which<0) throw new IllegalArgumentException("unknown launcher preset");
                    android.content.pm.PackageManager pm = activity.getPackageManager();
                    android.content.ComponentName[] components = new android.content.ComponentName[names.length];
                    int[] old = new int[names.length];
                    for (int i=0;i<names.length;i++) {
                        components[i]=new android.content.ComponentName(activity.getPackageName(), "app.aquamarine.messenger.AquaLauncher"+names[i]);
                        pm.getActivityInfo(components[i], android.content.pm.PackageManager.MATCH_DISABLED_COMPONENTS);
                        old[i]=pm.getComponentEnabledSetting(components[i]);
                    }
                    // Enable requested alias before disabling the old one. MainActivity is
                    // never disabled, and the explicit package-manager state is persistent.
                    final int enabled=android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_ENABLED;
                    final int disabled=android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_DISABLED;
                    final int flags=android.content.pm.PackageManager.DONT_KILL_APP;
                    try {
                        if (Build.VERSION.SDK_INT >= 33) {
                            java.util.ArrayList<android.content.pm.PackageManager.ComponentEnabledSetting> updates = new java.util.ArrayList<>();
                            for(int i=0;i<names.length;i++) {
                                boolean active=old[i]==enabled || (old[i]==android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_DEFAULT && i==0);
                                if(active!=(i==which)) updates.add(new android.content.pm.PackageManager.ComponentEnabledSetting(components[i],i==which?enabled:disabled,flags));
                            }
                            if(!updates.isEmpty()) pm.setComponentEnabledSettings(updates);
                        } else {
                            boolean active=old[which]==enabled || (old[which]==android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_DEFAULT && which==0);
                            if(!active) pm.setComponentEnabledSetting(components[which],enabled,flags);
                            for(int i=0;i<names.length;i++) if(i!=which && (old[i]==enabled || (old[i]==android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_DEFAULT && i==0))) pm.setComponentEnabledSetting(components[i],disabled,flags);
                        }
                        for(int i=0;i<names.length;i++) {
                            int state=pm.getComponentEnabledSetting(components[i]);
                            boolean on=state==enabled || (state==android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_DEFAULT && i==0);
                            if(on!=(i==which)) throw new IllegalStateException("launcher state not applied");
                        }
                    } catch (Exception error) {
                        for(int i=0;i<names.length;i++) try {if(pm.getComponentEnabledSetting(components[i])!=old[i])pm.setComponentEnabledSetting(components[i],old[i],flags);} catch(Exception ignored) {}
                        throw error;
                    }
                    status="launcher-updated";
                }
                java.util.Map<String,Object> out = new java.util.HashMap<>(); out.put("status",status); invoke.resolveObject(out);
            } catch (Exception e) { invoke.reject(e.getMessage(),"LAUNCHER_ICON_FAILED"); }
        });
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

    @Command
    public void pickFiles(Invoke invoke) {
        try {
            String id = invoke.getArgs().optString("location");
            boolean audio = invoke.getArgs().optBoolean("audio");
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .setType(audio ? "audio/*" : "*/*")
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

    @Command
    public void trimVideo(Invoke invoke) {
        try {
            org.json.JSONObject args = invoke.getArgs();
            MediaExtractor extractor = new MediaExtractor();
            try {
                extractor.setDataSource(args.getString("source"));
                MediaMuxer muxer = new MediaMuxer(args.getString("destination"), MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4);
                try {
                    copyVideo(extractor, muxer, args.optLong("startUs"), args.optLong("endUs", Long.MAX_VALUE),
                        args.optBoolean("mute"), args.optInt("rotation"));
                } finally {
                    muxer.release();
                }
            } finally {
                extractor.release();
            }
            invoke.resolve();
        } catch (Exception error) {
            invoke.reject(error.getMessage(), "VIDEO_EDIT_FAILED");
        }
    }

    private static void copyVideo(MediaExtractor source, MediaMuxer output, long startUs, long endUs,
                                  boolean mute, int rotation) throws Exception {
        int[] tracks = new int[source.getTrackCount()];
        java.util.Arrays.fill(tracks, -1);
        int video = -1;
        int audio = -1;
        int capacity = 1024 * 1024;
        for (int i = 0; i < tracks.length; i++) {
            MediaFormat format = source.getTrackFormat(i);
            String mime = format.getString(MediaFormat.KEY_MIME);
            if (mime == null) continue;
            if (mime.startsWith("video/") && video == -1) {
                video = i;
                int originalRotation = format.containsKey(MediaFormat.KEY_ROTATION) ? format.getInteger(MediaFormat.KEY_ROTATION) : 0;
                output.setOrientationHint(Math.floorMod(originalRotation + rotation, 360));
            } else if (!mute && mime.startsWith("audio/") && audio == -1) {
                audio = i;
            } else {
                continue;
            }
            if (format.containsKey(MediaFormat.KEY_MAX_INPUT_SIZE)) {
                capacity = Math.max(capacity, format.getInteger(MediaFormat.KEY_MAX_INPUT_SIZE));
            }
            tracks[i] = output.addTrack(format);
        }
        if (video < 0) throw new IllegalArgumentException("No video track");
        if (capacity > 32 * 1024 * 1024) throw new IllegalArgumentException("Video frames are too large");

        // Start at a decodable frame at or after the selected cut. The output
        // must never include samples that precede the user's selection.
        source.selectTrack(video);
        source.seekTo(startUs, MediaExtractor.SEEK_TO_NEXT_SYNC);
        long first = source.getSampleTime();
        if (first < startUs || first >= endUs) {
            throw new IllegalArgumentException("No keyframe in this range. Move the start earlier.");
        }
        if (audio >= 0) source.selectTrack(audio);
        source.seekTo(first, MediaExtractor.SEEK_TO_PREVIOUS_SYNC);

        ByteBuffer bytes = ByteBuffer.allocateDirect(capacity);
        MediaCodec.BufferInfo sample = new MediaCodec.BufferInfo();
        output.start();
        while (source.getSampleTrackIndex() >= 0) {
            long time = source.getSampleTime();
            if (time >= first && time < endUs) {
                int track = source.getSampleTrackIndex();
                int flags = source.getSampleFlags();
                if ((flags & MediaExtractor.SAMPLE_FLAG_ENCRYPTED) != 0) throw new IllegalArgumentException("Encrypted video");
                bytes.clear();
                int size = source.readSampleData(bytes, 0);
                if (size < 0 || size > capacity) throw new IllegalArgumentException("Could not read a video sample");
                sample.set(0, size, time - first,
                    (flags & MediaExtractor.SAMPLE_FLAG_SYNC) != 0 ? MediaCodec.BUFFER_FLAG_KEY_FRAME : 0);
                output.writeSampleData(tracks[track], bytes, sample);
            }
            if (!source.advance()) break;
        }
        output.stop();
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
