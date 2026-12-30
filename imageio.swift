import Foundation
import ImageIO
for i in 1...8 {
    let url = URL(fileURLWithPath:"\(i).heic")
    let src = CGImageSourceCreateWithURL(url as CFURL, nil)!
    let idx = CGImageSourceGetPrimaryImageIndex(src)
    let props = CGImageSourceCopyPropertiesAtIndex(src,idx,nil)! as NSDictionary
    print(i,"primary",idx,props[kCGImagePropertyPixelWidth]!, props[kCGImagePropertyPixelHeight]!,props[kCGImagePropertyOrientation] as Any)
    for n in [1,16,24,96] {
        let options: [CFString:Any] = [kCGImageSourceCreateThumbnailFromImageAlways:true, kCGImageSourceThumbnailMaxPixelSize:n,kCGImageSourceShouldCache:false,kCGImageSourceCreateThumbnailWithTransform:true]
        if let cg = CGImageSourceCreateThumbnailAtIndex(src,idx,options as CFDictionary) {
            print("max",n,"got",cg.width,cg.height,cg.colorSpace as Any)
        } else { print("max",n,"failed") }
    }
}
