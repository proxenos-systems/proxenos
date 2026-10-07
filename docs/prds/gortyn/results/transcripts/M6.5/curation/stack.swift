// gortyn/6.5 close — stack crops of ONE frame vertically: stack <out.png> <divider px> <part1.png> [part2.png ...]
// Parts are centred on a mid-grey canvas, top to bottom, with a visible grey divider between them,
// so the join is never mistaken for adjacency in the original frame. Pixels are copied, not resampled.
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

func fail(_ msg: String) -> Never {
    FileHandle.standardError.write((msg + "\n").data(using: .utf8)!)
    exit(1)
}

let args = CommandLine.arguments
guard args.count >= 4, let divider = Int(args[2]), divider >= 0 else {
    fail("usage: stack <out.png> <divider px> <part1.png> [part2.png ...]")
}
let parts: [CGImage] = args[3...].map { path in
    guard let src = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
          let img = CGImageSourceCreateImageAtIndex(src, 0, nil) else { fail("cannot read \(path)") }
    return img
}
let width = parts.map(\.width).max()!
let height = parts.map(\.height).reduce(0, +) + divider * (parts.count - 1)
// The frames carry one colour profile; keep the first part's so the pixels are not re-mapped.
let space = parts[0].colorSpace ?? CGColorSpace(name: CGColorSpace.sRGB)!
guard let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                          space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
    fail("cannot create a \(width)x\(height) context")
}
ctx.interpolationQuality = .none
ctx.setFillColor(CGColor(gray: 0.5, alpha: 1))
ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
var top = height  // CoreGraphics' origin is bottom-left; lay parts out from the top down
for img in parts {
    top -= img.height
    ctx.draw(img, in: CGRect(x: (width - img.width) / 2, y: top, width: img.width, height: img.height))
    top -= divider
}
guard let out = ctx.makeImage(),
      let dest = CGImageDestinationCreateWithURL(URL(fileURLWithPath: args[1]) as CFURL,
                                                 UTType.png.identifier as CFString, 1, nil) else {
    fail("cannot create \(args[1])")
}
CGImageDestinationAddImage(dest, out, nil)
guard CGImageDestinationFinalize(dest) else { fail("cannot write \(args[1])") }
