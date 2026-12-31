#[cfg(test)]
mod timing {
    use super::*;
    #[test]
    fn cards_order_time() {
        let v = View::of(&crate::camera::Camera::default_for(640, 360, 1.),true);
        let mut cards = Vec::new();
        for (z,r) in [(50.,0.),(30.,0.),(10.,0.),(-10.,0.),(-30.,0.),(-50.,0.),(0.,45_f64)] {
            cards.push(Plate{
                matrix: DMat4::from_translation(DVec3::new(320.,180.,z))
                    * DMat4::from_rotation_y(r.to_radians())
                    * DMat4::from_translation(DVec3::new(-120.,-90.,0.)),
                rect:Rect::from_size(240.,180.),
            });
        }
        let start=std::time::Instant::now();
        for _ in 0..4000 {std::hint::black_box(depth_order(std::hint::black_box(&cards),&v));}
        eprintln!("cards depth_order (unoptimized, us): {:.3}", start.elapsed().as_secs_f64()*250.);
    }
}
