"""Install the FCM service in a generated Aquamarine Android project."""

import json
import os
from pathlib import Path
import shutil
import sys
import xml.etree.ElementTree as ET

PACKAGE = "app.aquamarine.messenger"
MARKER = "// Aquamarine Firebase Messaging"
SERVICES = '''    <service android:name=".AquaFcmReceiver" android:exported="false">
      <intent-filter><action android:name="com.google.firebase.MESSAGING_EVENT" /></intent-filter>
    </service>
    <service android:name=".AquaFcmJob" android:exported="false"
      android:permission="android.permission.BIND_JOB_SERVICE" />
'''


def configure(app):
    main = app / "src/main"
    java = next((main / "java").rglob("MainActivity.kt")).parent
    shutil.copyfile(Path(__file__).with_name("AquaFcm.kt"), java / "AquaFcm.kt")
    manifest = main / "AndroidManifest.xml"
    text = manifest.read_text(encoding="utf-8")
    if ".AquaFcmReceiver" not in text:
        manifest.write_text(text.replace("</application>", SERVICES + "  </application>"), encoding="utf-8")

    gradle = app / "build.gradle.kts"
    text = gradle.read_text(encoding="utf-8")
    if MARKER not in text:
        gradle.write_text(text + f'\n{MARKER}\ndependencies {{\n'
                          '    implementation("com.google.firebase:firebase-messaging:25.0.1")\n'
                          '}\n', encoding="utf-8")

    source = os.environ.get("AQUA_FIREBASE_ANDROID_JSON")
    file = app / "google-services.json"
    if not source and file.is_file():
        source = file.read_text(encoding="utf-8")
    values = main / "res/values/aqua_firebase.xml"
    if not source:
        values.unlink(missing_ok=True)
        return
    config = json.loads(source)
    client = next((client for client in config["client"]
                   if client["client_info"]["android_client_info"]["package_name"] == PACKAGE), None)
    if client is None:
        raise ValueError(f"Firebase configuration has no client for {PACKAGE}")
    project = config["project_info"]
    fields = {
        "google_app_id": client["client_info"]["mobilesdk_app_id"],
        "gcm_defaultSenderId": project["project_number"],
        "google_api_key": client["api_key"][0]["current_key"],
        "project_id": project["project_id"],
    }
    resources = ET.Element("resources")
    for name, value in fields.items():
        ET.SubElement(resources, "string", name=name, translatable="false").text = value
    values.parent.mkdir(parents=True, exist_ok=True)
    ET.ElementTree(resources).write(values, encoding="utf-8", xml_declaration=True)


if __name__ == "__main__":
    configure(Path(sys.argv[1]))
