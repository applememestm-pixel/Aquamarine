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
