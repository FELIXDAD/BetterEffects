import Foundation
import ImageIO

func sample(_ filename:String) {
    var last=CFAbsoluteTimeGetCurrent()
    func mark(_ step:String) {
        let now=CFAbsoluteTimeGetCurrent()
        print(filename,step,Int((now-last)*1000000),"us")
        last=now
    }
    let file=URL(fileURLWithPath:filename)
    let src=CGImageSourceCreateWithURL(file as CFURL,nil)!
    let idx=CGImageSourceGetPrimaryImageIndex(src)
    let p=CGImageSourceCopyPropertiesAtIndex(src,idx,nil)! as NSDictionary
    mark("properties")
    print(p[kCGImagePropertyProfileName] as Any,p[kCGImagePropertyPixelWidth] as Any,p[kCGImagePropertyPixelHeight] as Any)
    let opts=[kCGImageSourceShouldCache:false,kCGImageSourceShouldCacheImmediately:false] as CFDictionary
    let image=CGImageSourceCreateImageAtIndex(src,idx,opts)!
    mark("lazy image")
    let space=image.colorSpace!
    print("ICC",space.name as Any,(space.copyICCData() as Data?)?.count as Any)
    mark("profile")
    let part=image.cropping(to:CGRect(x:0,y:0,width:1,height:1))!
    mark("crop 1x1")
    let ctx=CGContext(data:nil,width:1,height:1,bitsPerComponent:8,bytesPerRow:4,space:space,bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(part,in:CGRect(x:0,y:0,width:1,height:1))
    mark("draw 1x1")
    let src2=CGImageSourceCreateWithURL(file as CFURL,nil)!
    let small=[kCGImageSourceShouldCache:false,kCGImageSourceCreateThumbnailFromImageIfAbsent:true,kCGImageSourceThumbnailMaxPixelSize:96,kCGImageSourceCreateThumbnailWithTransform:true,kCGImageSourceSubsampleFactor:8] as [CFString:Any]
    if let icon=CGImageSourceCreateThumbnailAtIndex(src2,idx,small as CFDictionary) {
        print(icon.width,icon.height)
    }
    mark("preview, if absent and subsample 8")
}
for n in ["1.heic","same.jpg","12MP.heic","48MP.heic"] {
    autoreleasepool { sample(n) }
}
