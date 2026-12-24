// Refuses the mounts macOS starts on its own for disks that appear after this
// program does, and answers questions about one disk from the I/O registry.
// Compiled on the spot by scripts/dev/analyze-card.sh; it never writes, mounts,
// unmounts or ejects anything.
//
//   mount_blocker guard           refuse mounts until stdin closes
//   mount_blocker describe diskN  one JSON line about that disk
//
// While guarding it reads one command per line and answers one JSON line:
//
//   status        new disks, disks that left, number of refused mounts
//   allow diskNsM let that one partition be mounted, once
//   deny          withdraw the permission
//
// Disks are told apart by their registry id, not by "diskN": macOS gives the
// number of a disk that left to the next one that arrives.
//
// Disk images are ignored and can never be allowed. Only the tests compile
// with -D IMAGE_LAB, which turns that round: then nothing but the images
// inside the folder given with --lab exists, and every physical disk is left
// alone. The program the user runs does not contain that code.

import DiskArbitration
import Foundation
import IOKit

typealias Entry = io_registry_entry_t

func registryID(_ entry: Entry) -> UInt64 {
  var id: UInt64 = 0
  IORegistryEntryGetRegistryEntryID(entry, &id)
  return id
}

func property(_ entry: Entry, _ key: String) -> Any? {
  IORegistryEntryCreateCFProperty(entry, key as CFString, kCFAllocatorDefault, 0)?
    .takeRetainedValue()
}

/// The entry and everything above it in the service plane.
func lineage(_ entry: Entry) -> [Entry] {
  IOObjectRetain(entry)
  var line = [entry]
  while true {
    var parent: Entry = 0
    guard IORegistryEntryGetParentEntry(line.last!, kIOServicePlane, &parent) == KERN_SUCCESS
    else { return line }
    line.append(parent)
  }
}

func release(_ entries: [Entry]) { entries.forEach { IOObjectRelease($0) } }

func isMedia(_ entry: Entry) -> Bool { IOObjectConformsTo(entry, "IOMedia") != 0 }

struct Disk {
  let name: String
  let id: UInt64
  /// This media and every media it lives in.
  let mediaIDs: [UInt64]
  let isWhole: Bool
  let isImage: Bool
  let imagePath: String?
  let bytesWritten: UInt64?

  init(_ entry: Entry) {
    let line = lineage(entry)
    defer { release(line) }
    name = property(entry, "BSD Name") as? String ?? ""
    id = registryID(entry)
    mediaIDs = line.filter(isMedia).map(registryID)
    isWhole = property(entry, "Whole") as? Bool ?? false
    var image = false
    var path: String?
    var written: UInt64?
    for up in line {
      if written == nil, IOObjectConformsTo(up, "IOBlockStorageDriver") != 0,
        let counters = property(up, "Statistics") as? [String: Any],
        let bytes = counters["Bytes (Write)"] as? NSNumber
      {
        written = bytes.uint64Value
      }
      if let link = property(up, "Protocol Characteristics") as? [String: Any],
        link["Physical Interconnect"] as? String == "Virtual Interface"
      {
        image = true
        if let raw = link["Virtual Interface Location Path"] as? Data {
          path = String(decoding: raw.prefix { $0 != 0 }, as: UTF8.self)
        }
      }
    }
    isImage = image
    imagePath = path
    bytesWritten = written
  }
}

func allMedia() -> [Disk] {
  var iterator: io_iterator_t = 0
  guard
    IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOMedia"), &iterator)
      == KERN_SUCCESS
  else { return [] }
  defer { IOObjectRelease(iterator) }
  var found: [Disk] = []
  while case let entry = IOIteratorNext(iterator), entry != 0 {
    found.append(Disk(entry))
    IOObjectRelease(entry)
  }
  return found
}

func media(named name: String) -> Entry? {
  let entry = IOServiceGetMatchingService(
    kIOMainPortDefault, IOBSDNameMatching(kIOMainPortDefault, 0, name))
  return entry == 0 ? nil : entry
}

func reply(_ object: [String: Any]) {
  guard var line = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
  else { exit(3) }
  line.append(0x0A)
  let sent = line.withUnsafeBytes { write(1, $0.baseAddress, $0.count) }
  if sent != line.count { exit(3) }
}

// MARK: - Which disks are this program's business

#if IMAGE_LAB
  let labRoot: String = {
    let arguments = CommandLine.arguments
    guard let at = arguments.firstIndex(of: "--lab"), at + 1 < arguments.count,
      let real = realpath(arguments[at + 1], nil)
    else {
      fputs("mount_blocker: this build needs --lab DIR\n", stderr)
      exit(2)
    }
    defer { free(real) }
    return String(cString: real) + "/"
  }()

  func concernsUs(_ disk: Disk) -> Bool {
    guard disk.isImage, let path = disk.imagePath, let real = realpath(path, nil) else {
      return false
    }
    defer { free(real) }
    return String(cString: real).hasPrefix(labRoot)
  }
#else
  func concernsUs(_ disk: Disk) -> Bool { !disk.isImage }
#endif

// MARK: - describe

func describe(_ name: String) -> Never {
  guard let entry = media(named: name) else {
    reply(["present": false])
    exit(0)
  }
  let disk = Disk(entry)
  var answer: [String: Any] = [
    "present": true, "id": String(disk.id), "image": disk.isImage, "ours": concernsUs(disk),
  ]
  if let path = disk.imagePath { answer["imagePath"] = path }
  if let bytes = disk.bytesWritten { answer["bytesWritten"] = bytes }
  // The id in the partition table (GPT only), for "do two cards share it?".
  var children: io_iterator_t = 0
  if IORegistryEntryGetChildIterator(entry, kIOServicePlane, &children) == KERN_SUCCESS {
    while case let child = IOIteratorNext(children), child != 0 {
      if IOObjectConformsTo(child, "IOGUIDPartitionScheme") != 0,
        let id = property(child, "UUID") as? String
      {
        answer["tableID"] = id
      }
      IOObjectRelease(child)
    }
    IOObjectRelease(children)
  }
  reply(answer)
  exit(0)
}

// MARK: - guard

final class Blocker {
  let queue = DispatchQueue(label: "mount-blocker")
  let session: DASession
  let known: Set<UInt64>
  let knownWhole: [UInt64: String]
  var allowed: UInt64?
  var refused = 0
  var isReady = false

  init?() {
    guard let session = DASessionCreate(kCFAllocatorDefault) else { return nil }
    self.session = session
    let present = allMedia()
    known = Set(present.map(\.id))
    knownWhole = Dictionary(
      present.filter { $0.isWhole && $0.mediaIDs.count == 1 && concernsUs($0) }
        .map { ($0.id, $0.name) }, uniquingKeysWith: { first, _ in first })
  }

  func isNew(_ disk: Disk) -> Bool { known.isDisjoint(with: disk.mediaIDs) }

  func mayMount(_ target: DADisk) -> Bool {
    let entry = DADiskCopyIOMedia(target)
    // Network volumes have no media and are not disks.
    guard entry != 0 else { return true }
    defer { IOObjectRelease(entry) }
    let disk = Disk(entry)
    guard isNew(disk), concernsUs(disk) else { return true }
    if disk.id == allowed {
      allowed = nil
      return true
    }
    refused += 1
    return false
  }

  func start() {
    let me = Unmanaged.passUnretained(self).toOpaque()
    DASessionSetDispatchQueue(session, queue)
    DARegisterDiskMountApprovalCallback(
      session, nil,
      { disk, context in
        let blocker = Unmanaged<Blocker>.fromOpaque(context!).takeUnretainedValue()
        if blocker.mayMount(disk) { return nil }
        return Unmanaged.passRetained(
          DADissenterCreate(
            kCFAllocatorDefault, DAReturn(kDAReturnNotPermitted),
            "Coverly: automatic mounts are off" as CFString))
      }, me)
    // macOS answers this one for the disks already there: the first answer
    // shows that the session, and the refusal registered before it, are live.
    DARegisterDiskAppearedCallback(
      session, nil,
      { _, context in
        let blocker = Unmanaged<Blocker>.fromOpaque(context!).takeUnretainedValue()
        if !blocker.isReady {
          blocker.isReady = true
          reply(["ready": true])
        }
      }, me)
  }

  func answer(_ line: String) {
    let words = line.split(separator: " ").map(String.init)
    switch words.first {
    case "status":
      let present = allMedia()
      let here = Set(present.map(\.id))
      reply([
        "new": present.filter {
          $0.isWhole && $0.mediaIDs.count == 1 && isNew($0) && concernsUs($0)
        }.map(\.name).sorted(),
        "gone": knownWhole.filter { !here.contains($0.key) }.map(\.value).sorted(),
        "refused": refused,
      ])
    case "allow" where words.count == 2:
      guard let entry = media(named: words[1]) else {
        reply(["ok": false])
        return
      }
      let disk = Disk(entry)
      IOObjectRelease(entry)
      guard isNew(disk), concernsUs(disk) else {
        reply(["ok": false])
        return
      }
      allowed = disk.id
      reply(["ok": true])
    case "deny":
      allowed = nil
      reply(["ok": true])
    default:
      reply(["ok": false])
    }
  }
}

signal(SIGPIPE, SIG_IGN)
let arguments = CommandLine.arguments
if arguments.count >= 3, arguments[1] == "describe" { describe(arguments[2]) }
guard arguments.count >= 2, arguments[1] == "guard", let blocker = Blocker() else {
  fputs("usage: mount_blocker guard | describe diskN\n", stderr)
  exit(2)
}
blocker.start()
DispatchQueue.global().async {
  while let line = readLine() { blocker.queue.sync { blocker.answer(line) } }
  // The script closed the pipe, or died: there is nobody left to guard for.
  exit(0)
}
dispatchMain()
