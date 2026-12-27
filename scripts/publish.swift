// Publish within the destination volume. A failed exchange leaves the previous
// installation intact. After a swap only the staging directory contains it.
import Darwin
import Foundation

let args = CommandLine.arguments
guard args.count == 3 else { exit(2) }
let staging = args[1]
let destination = args[2]
var status = stat()
var flags = UInt32(RENAME_EXCL)
if lstat(destination, &status) == 0 {
    guard (status.st_mode & S_IFMT) == S_IFDIR,
          Bundle(path: destination)?.bundleIdentifier == "site.mahui.arclight" else {
        FileHandle.standardError.write(Data("同名目录不是弧光，原文件已保留。\n".utf8))
        exit(1)
    }
    flags = UInt32(RENAME_SWAP)
} else if errno != ENOENT {
    perror("lstat")
    exit(1)
}
guard renamex_np(staging, destination, flags) == 0 else {
    perror("renamex_np")
    exit(1)
}
