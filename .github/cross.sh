set -eo pipefail
if ! command -v cargo-zigbuild > /dev/null; then pip install -q --break-system-packages ziglang cargo-zigbuild || pip install -q ziglang cargo-zigbuild; fi; rustup target add aarch64-apple-darwin > /dev/null 2>&1
M=$RUNNER_TEMP/cross; mkdir -p $M; F=$M/fw; mkdir -p $F
for one in AGL:A ARKit:A AVFAudio:A AVFoundation:A AVKit:A AVRouting:A Accelerate:A Accessibility:A AccessoryAccess:A Accounts:A ActivityKit:A AdServices:A AdSupport:A AddressBook:A AppIntents:A AppIntentsTypeSupport:A AppKit:C AppTrackingTransparency:A AppleScriptKit:A AppleScriptObjC:A ApplicationServices:A AudioAccessoryKit:A AudioToolbox:A AudioUnit:A AudioVideoBridging:A AuthenticationServices:A AutomaticAssessmentConfiguration:A Automator:A BackgroundAssets:A BackgroundTasks:A BrowserEngineCore:A BrowserEngineKit:A BusinessChat:A CFNetwork:A CLLogEntry:A CalendarStore:A CallKit:A CarKey:A Carbon:A Charts:A Cinematic:A ClassKit:A ClassKitUI:A CloudKit:A Cocoa:A Collaboration:A ColorSync:A Combine:A CompositorServices:A ComputeGraph:A ContactProvider:A Contacts:A ContactsUI:A CoreAI:A CoreAudio:A CoreAudioKit:A CoreAudioTypes:A CoreBluetooth:A CoreData:A CoreDisplay:A CoreFoundation:A CoreGraphics:A CoreHID:A CoreHaptics:A CoreImage:A CoreLocation:A CoreMIDI:A CoreMIDIServer:A CoreML:A CoreMedia:A CoreMediaIO:A CoreMotion:A CoreServices:A CoreSpotlight:A CoreTelephony:A CoreText:A CoreTransferable:A CoreVideo:A CoreWLAN:A CrashReportExtension:A CreateML:A CreateMLComponents:A CryptoKit:A CryptoTokenKit:A DVDPlayback:A DataDetection:A DeclaredAgeRange:A DeveloperToolsSupport:A DeviceActivity:A DeviceCheck:A DeviceDiscoveryExtension:A DirectoryService:A DiscRecording:A DiscRecordingUI:A DiskArbitration:A DiskImageKit:A DockKit:A DriverKit:A EventKit:A ExceptionHandling:A ExecutionPolicy:A ExtensionFoundation:A ExtensionKit:A ExternalAccessory:A FSKit:A FamilyControls:A FileProvider:A FileProviderUI:A FinanceKit:A FinanceKitUI:A FinderSync:A ForceFeedback:A Foundation:C FoundationModels:A GLKit:A GLUT:A GSS:A GameController:A GameKit:A GameSave:A GameplayKit:A GeoToolbox:A GroupActivities:A HealthKit:A Hypervisor:A ICADevices:A IOBluetooth:A IOBluetoothUI:A IOKit:A IOSurface:A IOUSBHost:A IdentityDocumentServices:A IdentityDocumentServicesUI:A IdentityLookup:A ImageCaptureCore:A ImageIO:A ImagePlayground:A ImmersiveMediaSupport:A InputMethodKit:A InstallerPlugins:A InstantMessage:A Intents:A IntentsUI:A JavaNativeFoundation:A JavaRuntimeSupport:A JavaScriptCore:A JavaVM:A Kerberos:A Kernel:A KernelManagement:A LDAP:A LatentSemanticMapping:A LightweightCodeRequirements:A LinkPresentation:A LinkSecurity:A LiveCommunicationKit:A LocalAuthentication:A LocalAuthenticationEmbeddedUI:A MLCompute:A MailKit:A ManagedApp:A ManagedAppDistribution:A ManagedSettings:A MapKit:A Matter:A MatterSupport:A MediaAccessibility:A MediaExtension:A MediaIntelligence:A MediaIntents:A MediaLibrary:A MediaPlayer:A MediaToolbox:A Message:B Metal:A MetalFX:A MetalKit:A MetalPerformancePrimitives:A MetalPerformanceShaders:A MetalPerformanceShadersGraph:A MetricKit:A ModelIO:A MultipeerConnectivity:A MusicKit:A MusicUnderstanding:A NaturalLanguage:A NearbyInteraction:A NetFS:A Network:A NetworkExtension:A NotificationCenter:A NowPlaying:A OSAKit:A OSLog:A OpenAL:A OpenCL:A OpenDirectory:A OpenGL:A PCSC:A PDFKit:A PHASE:A PaperKit:A ParavirtualizedGraphics:A PassKit:A PencilKit:A PermissionKit:A Photos:A PhotosUI:A PreferencePanes:A ProximityReaderStub:A PushKit:A PushToTalk:A QTKit:A Quartz:A QuartzCore:A QuickLook:A QuickLookThumbnailing:A QuickLookUI:A RealityFoundation:A RealityKit:A RelevanceKit:A ReplayKit:A Ruby:2.6 SafariServices:A SafetyKit:A SceneKit:A ScreenCaptureKit:A ScreenSaver:A ScreenTime:A ScriptingBridge:A Security:A SecurityFoundation:A SecurityInterface:A SecurityUI:A SensitiveContentAnalysis:A SensorKit:A ServiceManagement:A SharedWithYou:A SharedWithYouCore:A ShazamKit:A Social:A SoundAnalysis:A SpatialPreview:A Speech:A SpriteKit:A StateReporting:A StickerFoundation:A StickerKit:A StoreKit:A SuggestedActions:A SwiftData:A SwiftUI:A SwiftUICore:A Symbols:A SyncServices:A System:B SystemConfiguration:A SystemExtensions:A TWAIN:A TabularData:A Tcl:8.5 TelephonyMessagingKit:A ThreadNetwork:A TipKit:A Tk:8.5 Translation:A USDKit:A UniformTypeIdentifiers:A UserNotifications:A UserNotificationsUI:A VideoDecodeAcceleration:A VideoSubscriberAccount:A VideoToolbox:A Virtualization:A Vision:A VisionKit:A VisualIntelligence:A WeatherKit:A WebKit:A WiFiAware:A WidgetKit:A WorkoutKit:A _ARKit_SwiftUI:A _AVKit_SwiftUI:A _AppIntents_AppKit:A _AppIntents_HealthKit:A _AppIntents_SwiftUI:A _AuthenticationServices_SwiftUI:A _CompositorServices_SwiftUI:A _Contacts_AppIntents:A _CoreData_CloudKit:A _CoreSpotlight_FoundationModels:A _DeviceActivity_SwiftUI:A _FinanceKit_AppIntents:A _FoundationModels_AppKit:A _FoundationModels_SwiftUI:A _GeoToolbox_AppIntents:A _GroupActivities_AppKit:A _Intents_TipKit:A _LinkPresentation_AppIntents:A _LocalAuthentication_SwiftUI:A _LocationEssentials:A _ManagedAppDistribution_SwiftUI:A _MapKit_SwiftUI:A _MediaIntents_AppIntents:A _MediaPlayer_AppIntents:A _MusicKit_SwiftUI:A _NowPlaying_AppIntents:A _PassKit_SwiftUI:A _PermissionKit_AppKit:A _PermissionKit_SwiftUI:A _PhotosUI_SwiftUI:A _PhotosUI_WidgetKit:A _Photos_AppIntents:A _QuickLook_SwiftUI:A _RealityKit_ComputeGraph:A _RealityKit_SwiftUI:A _SceneKit_SwiftUI:A _ScreenCaptureKit_SwiftUI:A _SharedWithYou_AppIntents:A _SpatialPreview_SwiftUI:A _SpatialPreview_USDKit:A _SpriteKit_SwiftUI:A _StoreKit_SwiftUI:A _SwiftData_CoreData:A _SwiftData_SwiftUI:A _Translation_SwiftUI:A _USDKit_RealityKit:A _UserNotifications_AppIntents:A _Vision_FoundationModels:A _WebKit_SwiftUI:A _WorkoutKit_SwiftUI:A iTunesLibrary:A vecLib:A vmnet:A; do
  n=${one%:*}; mkdir -p $F/$n.framework; printf -- "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos, arm64e-macos ]\ninstall-name: '/System/Library/Frameworks/$n.framework/Versions/${one#*:}/$n'\nexports:\n  - targets: [ arm64-macos, arm64e-macos ]\n    symbols: [ _bae_only_a_name_$n ]\n...\n" > $F/$n.framework/$n.tbd
done
printf -- "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos, arm64e-macos ]\ninstall-name: '/usr/lib/libobjc.A.dylib'\nexports:\n  - targets: [ arm64-macos, arm64e-macos ]\n    symbols: [ _bae_only_a_name_objc ]\n...\n" > $F/libobjc.tbd
export RUSTFLAGS="-Clink-arg=-F$F -Clink-arg=-L$F -Clink-arg=-undefined -Clink-arg=dynamic_lookup" CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_STRIP=symbols CARGO_PROFILE_TEST_STRIP=symbols CARGO_TARGET_DIR=$M/target
stubs() {
# (Two files of the shell need Apple's headers: they do nothing here.)
for f in apps/bae/src/shell/mac_panels.m apps/bae/src/file_association.m; do python3 .github/stub.py "$f"
done
}
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=symbols
mac=aarch64-apple-darwin
out=$PWD/output
mkdir -p "$out"
test_programs() {
  local tag=$1
  mkdir -p "$out/$tag"
  cargo-zigbuild test --target "$mac" --release --no-run --locked -p bae-effects \
    --test ae_cost "${targets[@]}" \
    --message-format=json-render-diagnostics | jq -r 'select(.reason=="compiler-artifact" and .executable!=null and .profile.test==true) | [.target.name,.executable] | @tsv' > "$out/$tag.tsv"
  while read -r name path; do cp "$path" "$out/$tag/$name"; done < "$out/$tag.tsv"
  test -s "$out/$tag/ae_cost"
  tar -C "$out" -czf "$out/$tag.tgz" "$tag"
}
targets=(--test blur_sharpen --test perspective --test distort)
stubs
cli() {
  cargo-zigbuild build --release --locked --target "$mac" -p bae -p bae-aex-runner
  tar -C "$M/target/$mac/release" -czf "$out/$1.tgz" bae bae-aex-runner
}
if [ "$BASELINE" = yes ]; then
  git restore --source HEAD^ --worktree -- crates/bae-effects/src
  test_programs old
  cli base-cli
  git restore --source HEAD --worktree -- crates/bae-effects/src
  cp .github/prior-smart.wgsl crates/bae-effects/src/categories/blur_sharpen/optics/smart.wgsl
  for f in bezier.rs bezier.wgsl; do cp .github/prior-$f crates/bae-effects/src/effects/distort/warps/$f; done
  test_programs quality
  git restore --source HEAD --worktree -- crates/bae-effects/src
fi
test_programs new
cli cli

# Run the additional keying and channel checks sequentially on this runner.
cp -R .github/next/crates/bae-effects/tests/. crates/bae-effects/tests/
targets=(--test channel --test keying_matte --test color)
test_programs second-old
cp -R .github/next/crates/bae-effects/. crates/bae-effects/
cargo fmt -p bae-effects -- --check
cargo clippy --locked -p bae-effects --all-targets -- -D warnings
test_programs second-new
cli second-cli
