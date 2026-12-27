// App icon rendered from the same 48-unit mark as ui/index.html.
import AppKit
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let destination = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let space = CGColorSpace(name: CGColorSpace.sRGB)!
func rgb(_ hex: Int, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(colorSpace: space, components: [CGFloat((hex>>16)&255)/255, CGFloat((hex>>8)&255)/255, CGFloat(hex&255)/255, alpha])!
}
func gradient(_ a:CGColor, _ b:CGColor) -> CGGradient {
    CGGradient(colorsSpace: space, colors: [a,b] as CFArray, locations:nil)!
}
func render(_ pixels: Int, file: String) throws {
    let cg = CGContext(data: nil, width:pixels, height:pixels, bitsPerComponent:8, bytesPerRow:pixels*4, space:space, bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue)!
    let zoom = CGFloat(pixels)/1024
    cg.scaleBy(x:zoom,y:zoom)
    let frame = CGRect(x:100,y:100,width:824,height:824)
    let square = CGPath(roundedRect:frame,cornerWidth:183,cornerHeight:183,transform:nil)
    cg.saveGState()
    cg.setShadow(offset:CGSize(width:0,height:-10*zoom),blur:24*zoom,color:rgb(0x060912,0.4))
    cg.setFillColor(rgb(0x121820));cg.addPath(square);cg.fillPath()
    cg.restoreGState()
    cg.saveGState()
    cg.addPath(square);cg.clip()
    cg.drawLinearGradient(gradient(rgb(0x323b47),rgb(0x0b0e14)),start:CGPoint(x:350,y:925),end:CGPoint(x:550,y:290),options:[.drawsBeforeStartLocation,.drawsAfterEndLocation])
    cg.drawRadialGradient(gradient(rgb(0x588c5f,0.6),rgb(0x367865,0)),startCenter:CGPoint(x:435,y:455),startRadius:0,endCenter:CGPoint(x:440,y:445),endRadius:455,options:[])
    cg.addPath(square);cg.setStrokeColor(rgb(0xbdd5ed,0.25));cg.setLineWidth(5);cg.strokePath()
    cg.restoreGState()
    let mark=CGMutablePath()
    let paths: [[(CGFloat,CGFloat)]] = [
        [(2,41),(20.8,5.5),(27.4,5.5),(35.0,20.2),(28.2,23),(24,14.3),(16.6,29.1),(45.8,18.1),(41,27.3),(11.9,38.1),(10.5,41)],
        [(32.5,33.3),(39.5,30.7),(45,41),(36.2,41)]
    ]
    for points in paths {
        mark.addLines(between:points.map{CGPoint(x:512+($0.0-24)*15.6,y:516-($0.1-24)*15.6)})
        mark.closeSubpath()
    }
    cg.saveGState()
    cg.setShadow(offset:CGSize(width:0,height:-17*zoom),blur:30*zoom,color:rgb(0x02060a,0.55))
    cg.setFillColor(rgb(0x519b78));cg.translateBy(x:0,y:-9);cg.addPath(mark);cg.fillPath()
    cg.restoreGState()
    cg.saveGState()
    cg.addPath(mark);cg.clip()
    cg.drawLinearGradient(gradient(rgb(0xefffa6),rgb(0xa0fb72)),start:CGPoint(x:520,y:800),end:CGPoint(x:510,y:370),options:[.drawsBeforeStartLocation,.drawsAfterEndLocation])
    cg.drawLinearGradient(gradient(rgb(0x24e8d9,0.93),rgb(0x66f5c9,0)),start:CGPoint(x:800,y:245),end:CGPoint(x:495,y:485),options:[.drawsBeforeStartLocation,.drawsAfterEndLocation])
    cg.setLineWidth(4);cg.setStrokeColor(rgb(0xffffff,0.5));cg.addPath(mark);cg.strokePath()
    cg.restoreGState()
    let out = CGImageDestinationCreateWithURL(destination.appendingPathComponent(file) as CFURL,UTType.png.identifier as CFString,1,nil)!
    CGImageDestinationAddImage(out,cg.makeImage()!,nil)
    guard CGImageDestinationFinalize(out) else {throw CocoaError(.fileWriteUnknown)}
}
for size in [16,32,128,256,512] {
    try render(size, file:"icon_\(size)x\(size).png")
    try render(size*2, file:"icon_\(size)x\(size)@2x.png")
}
