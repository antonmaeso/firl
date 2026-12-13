// Reads a phone's screenshot, for scripts/phone-tests.py (which builds it):
//     read-screen qr <picture>            the text of the QR code
//     read-screen find <picture> <text>   "x y" of the middle of that text
import Foundation
import Vision

func fail(_ why: String) -> Never {
    FileHandle.standardError.write(Data((why + "\n").utf8))
    exit(1)
}

let args = CommandLine.arguments
guard args.count >= 3 else { fail("usage: read-screen qr|find <picture> [text]") }
let url = URL(fileURLWithPath: args[2])
guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
      let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
else { fail("not a picture") }
let handler = VNImageRequestHandler(cgImage: image)

if args[1] == "qr" {
    let request = VNDetectBarcodesRequest()
    request.symbologies = [.qr]
    try handler.perform([request])
    guard let code = request.results?.compactMap({ $0.payloadStringValue }).first else { fail("no QR code found") }
    print(code)
} else {
    guard args.count == 4 else { fail("find what?") }
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    try handler.perform([request])
    let box = request.results?.first { $0.topCandidates(1).first?.string == args[3] }?.boundingBox
    guard let box = box else { fail("“\(args[3])” isn't in the picture") }
    // Vision counts from the bottom left, in parts of the whole.
    print(Int(box.midX * CGFloat(image.width)), Int((1 - box.midY) * CGFloat(image.height)))
}
