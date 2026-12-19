// Makes a real 6-second H.264 + AAC stream with Apple's encoder, cut into HLS segments.
import AVFoundation
import UniformTypeIdentifiers
let out = URL(fileURLWithPath: CommandLine.arguments[1])
final class Sink: NSObject, AVAssetWriterDelegate {
    var n = 0, list = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:2\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MAP:URI=\"init.mp4\"\n"
    func assetWriter(_ w: AVAssetWriter, didOutputSegmentData d: Data, segmentType t: AVAssetSegmentType) {
        if t == .initialization { try! d.write(to: out.appendingPathComponent("init.mp4")); return }
        n += 1; try! d.write(to: out.appendingPathComponent("\(n).m4s")); list += "#EXTINF:2.0,\n\(n).m4s\n"
    }
}
let w = AVAssetWriter(contentType: .mpeg4Movie), sink = Sink()
w.outputFileTypeProfile = .mpeg4AppleHLS
w.preferredOutputSegmentInterval = CMTime(seconds: 2, preferredTimescale: 600)
w.initialSegmentStartTime = .zero
w.delegate = sink
let v = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 320, AVVideoHeightKey: 180,
    AVVideoCompressionPropertiesKey: [AVVideoMaxKeyFrameIntervalKey: 30]])
let px = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: v, sourcePixelBufferAttributes: [
    kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: 320, kCVPixelBufferHeightKey as String: 180])
let a = AVAssetWriterInput(mediaType: .audio, outputSettings: [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 44100, AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 64000])
w.add(v); w.add(a); precondition(w.startWriting(), "\(String(describing: w.error))"); w.startSession(atSourceTime: .zero)
var fmt: CMAudioFormatDescription?
var asbd = AudioStreamBasicDescription(mSampleRate: 44100, mFormatID: kAudioFormatLinearPCM, mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
    mBytesPerPacket: 2, mFramesPerPacket: 1, mBytesPerFrame: 2, mChannelsPerFrame: 1, mBitsPerChannel: 16, mReserved: 0)
CMAudioFormatDescriptionCreate(allocator: nil, asbd: &asbd, layoutSize: 0, layout: nil, magicCookieSize: 0, magicCookie: nil, extensions: nil, formatDescriptionOut: &fmt)
let group = DispatchGroup(); group.enter(); group.enter()
var frame = 0, block = 0
v.requestMediaDataWhenReady(on: DispatchQueue(label: "v")) {
    while v.isReadyForMoreMediaData {
        if frame == 180 { v.markAsFinished(); group.leave(); return }
        var b: CVPixelBuffer?; CVPixelBufferPoolCreatePixelBuffer(nil, px.pixelBufferPool!, &b)
        CVPixelBufferLockBaseAddress(b!, []); memset(CVPixelBufferGetBaseAddress(b!)!, Int32(frame), CVPixelBufferGetDataSize(b!)); CVPixelBufferUnlockBaseAddress(b!, [])
        px.append(b!, withPresentationTime: CMTime(value: CMTimeValue(frame), timescale: 30)); frame += 1
    }
}
a.requestMediaDataWhenReady(on: DispatchQueue(label: "a")) {
    while a.isReadyForMoreMediaData {
        if block == 60 { a.markAsFinished(); group.leave(); return }
        var s = (0..<4410).map { Int16(8000 * sin(Double(block * 4410 + $0) * 440 * 2 * .pi / 44100)) }
        var bb: CMBlockBuffer?; CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: 8820, blockAllocator: nil, customBlockSource: nil, offsetToData: 0, dataLength: 8820, flags: 0, blockBufferOut: &bb)
        CMBlockBufferReplaceDataBytes(with: &s, blockBuffer: bb!, offsetIntoDestination: 0, dataLength: 8820)
        var sb: CMSampleBuffer?; CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: nil, dataBuffer: bb!, formatDescription: fmt!, sampleCount: 4410,
            presentationTimeStamp: CMTime(value: CMTimeValue(block * 4410), timescale: 44100), packetDescriptions: nil, sampleBufferOut: &sb)
        a.append(sb!); block += 1
    }
}
group.wait()
let done = DispatchSemaphore(value: 0); w.finishWriting { done.signal() }; done.wait()
precondition(w.status == .completed, "\(String(describing: w.error))")
try! (sink.list + "#EXT-X-ENDLIST\n").write(to: out.appendingPathComponent("media.m3u8"), atomically: true, encoding: .utf8)
