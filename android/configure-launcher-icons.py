#!/usr/bin/env python3
"""Idempotently install real launcher aliases and existing Aquamarine icon art.
The actual MainActivity remains enabled for profile links, notifications and
pinned shortcuts; there is exactly one enabled launcher alias by default.
"""
from pathlib import Path
import shutil, sys, xml.etree.ElementTree as ET
A = 'http://schemas.android.com/apk/res/android'
ET.register_namespace('android', A)
attr = lambda k: '{'+A+'}'+k
modes = ('Default', 'Pearl', 'Tide', 'Crystal', 'Bubbles')

def configure(app: Path, public: Path):
    manifest = app/'src/main/AndroidManifest.xml'
    root = ET.parse(manifest).getroot()
    application = root.find('application')
    activities = [a for a in application.findall('activity') if a.get(attr('name'),'').endswith('MainActivity')]
    if len(activities) != 1: raise RuntimeError('exactly one MainActivity expected')
    main = activities[0]; target = main.get(attr('name'))
    for f in list(main.findall('intent-filter')):
        acts = {x.get(attr('name')) for x in f.findall('action')}
        cats = {x.get(attr('name')) for x in f.findall('category')}
        if 'android.intent.action.MAIN' in acts and ('android.intent.category.LAUNCHER' in cats or 'android.intent.category.LEANBACK_LAUNCHER' in cats): main.remove(f)
    for alias in list(application.findall('activity-alias')):
        if alias.get(attr('name'),'').startswith('app.aquamarine.messenger.AquaLauncher'): application.remove(alias)
    draw = app/'src/main/res/drawable-nodpi'; draw.mkdir(parents=True,exist_ok=True)
    for mode in modes:
        default = mode=='Default'
        icon = '@mipmap/ic_launcher' if default else '@drawable/aqua_icon_'+mode.lower()
        if not default: shutil.copyfile(public/(mode.lower()+'.webp'),draw/('aqua_icon_'+mode.lower()+'.webp'))
        alias = ET.SubElement(application,'activity-alias', {attr('name'):'app.aquamarine.messenger.AquaLauncher'+mode, attr('targetActivity'):target, attr('enabled'):str(default).lower(), attr('exported'):'true', attr('icon'):icon, attr('label'):'@string/app_name'})
        f=ET.SubElement(alias,'intent-filter'); ET.SubElement(f,'action',{attr('name'):'android.intent.action.MAIN'}); ET.SubElement(f,'category',{attr('name'):'android.intent.category.LAUNCHER'}); ET.SubElement(f,'category',{attr('name'):'android.intent.category.LEANBACK_LAUNCHER'})
    ET.indent(root, space='    '); ET.ElementTree(root).write(manifest,encoding='utf-8',xml_declaration=True)

if __name__=='__main__':
    configure(Path(sys.argv[1]),Path(__file__).resolve().parent.parent/'crates/aqua-client-ui/ui/public')
