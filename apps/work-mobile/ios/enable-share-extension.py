"""Opt in on a signing checkout with App Group profiles for both bundle IDs."""

from pathlib import Path
import plistlib

root = Path(__file__).resolve().parent
project = root / 'Runner.xcodeproj/project.pbxproj'
runner = root / 'Runner/Runner.entitlements'
settings = project.read_text()
entitlements = plistlib.loads(runner.read_bytes())

# Keep the default Runner archive independent of the extension's provisioning
# profile. Attach it before Flutter's Thin Binary phase to avoid a build cycle.
if 'CA5500000000000000000040' in settings:
    raise SystemExit('ShareExtension is already embedded')


def insert_before(marker, lines):
    global settings
    if settings.count(marker) != 1:
        raise SystemExit(f'Unexpected Runner project structure at {marker}')
    settings = settings.replace(marker, lines + '\n' + marker)


insert_before('/* End PBXBuildFile section */', '''		CA5500000000000000000040 /* ShareExtension.appex in Embed App Extensions */ = {isa = PBXBuildFile; fileRef = CA5500000000000000000006; settings = {ATTRIBUTES = (RemoveHeadersOnCopy, ); }; };''')
insert_before('/* End PBXCopyFilesBuildPhase section */', '''		CA5500000000000000000041 /* Embed App Extensions */ = {
			isa = PBXCopyFilesBuildPhase;
			buildActionMask = 2147483647;
			dstPath = "";
			dstSubfolderSpec = 13;
			files = (CA5500000000000000000040,);
			name = "Embed App Extensions";
			runOnlyForDeploymentPostprocessing = 0;
		};''')
insert_before('/* End PBXContainerItemProxy section */', '''		CA5500000000000000000042 /* PBXContainerItemProxy */ = {
			isa = PBXContainerItemProxy;
			containerPortal = 97C146E61CF9000F007C117D;
			proxyType = 1;
			remoteGlobalIDString = CA5500000000000000000021;
			remoteInfo = ShareExtension;
		};''')
insert_before('/* End PBXTargetDependency section */', '''		CA5500000000000000000043 /* PBXTargetDependency */ = {
			isa = PBXTargetDependency;
			target = CA5500000000000000000021;
			targetProxy = CA5500000000000000000042;
		};''')
insert_before('\t\t\t\t3B06AD1E1E4923F5004D2608 /* Thin Binary */,',
              '\t\t\t\tCA5500000000000000000041 /* Embed App Extensions */,')
insert_before('\t\t\t);\n\t\t\tname = Runner;',
              '\t\t\t\tCA5500000000000000000043 /* PBXTargetDependency */,')
marker = 'CODE_SIGN_ENTITLEMENTS = Runner/Runner.entitlements;'
if settings.count(marker) != 3:
    raise SystemExit('Unexpected Runner signing settings')
settings = settings.replace(marker, marker + '\n\t\t\t\tWORKRPI_SHARE_GROUP = group.com.pirust.rpiwork.mobile;')
groups = entitlements.setdefault('com.apple.security.application-groups', [])
if '$(WORKRPI_SHARE_GROUP)' not in groups:
    groups.append('$(WORKRPI_SHARE_GROUP)')
runner.write_bytes(plistlib.dumps(entitlements))
project.write_text(settings)
