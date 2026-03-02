use std::env;
use std::fmt::Write as FmtWrite;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy)]
enum SceneKind {
    Gallery,
    Orbit,
    Monolith,
}

impl SceneKind {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "gallery" => Some(Self::Gallery),
            "orbit" => Some(Self::Orbit),
            "monolith" => Some(Self::Monolith),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Gallery => "gallery",
            Self::Orbit => "orbit",
            Self::Monolith => "monolith",
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Quality {
    Draft,
    Film,
    Insane,
}

impl Quality {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "draft" => Some(Self::Draft),
            "film" => Some(Self::Film),
            "insane" => Some(Self::Insane),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Film => "film",
            Self::Insane => "insane",
        }
    }

    fn defaults(self) -> (usize, usize) {
        match self {
            Self::Draft => (14, 8),
            Self::Film => (48, 14),
            Self::Insane => (180, 22),
        }
    }
}

#[derive(Debug, Clone)]
struct Config {
    width: usize,
    height: usize,
    scene: SceneKind,
    quality: Quality,
    samples_per_pixel: usize,
    max_bounces: usize,
    threads: usize,
    seed: u64,
    output: String,
}

impl Config {
    fn parse() -> Result<Self, String> {
        let mut width = 960usize;
        let mut height = 540usize;
        let mut scene = SceneKind::Gallery;
        let mut quality = Quality::Film;
        let mut samples_override: Option<usize> = None;
        let mut bounces_override: Option<usize> = None;
        let mut threads_override: Option<usize> = None;
        let mut seed = seed_from_time();
        let mut output = String::from("lumenforge.ppm");

        let args: Vec<String> = env::args().skip(1).collect();
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--width" => width = parse_value(&args, &mut i, "--width")?,
                "--height" => height = parse_value(&args, &mut i, "--height")?,
                "--seed" => seed = parse_value(&args, &mut i, "--seed")?,
                "--samples" => samples_override = Some(parse_value(&args, &mut i, "--samples")?),
                "--bounces" => bounces_override = Some(parse_value(&args, &mut i, "--bounces")?),
                "--threads" => threads_override = Some(parse_value(&args, &mut i, "--threads")?),
                "--output" => output = next_arg(&args, &mut i, "--output")?,
                "--scene" => {
                    let raw = next_arg(&args, &mut i, "--scene")?;
                    scene = SceneKind::parse(&raw).ok_or_else(|| {
                        format!(
                            "Invalid scene: {raw}\nSupported: gallery | orbit | monolith\n\n{}",
                            usage()
                        )
                    })?;
                }
                "--quality" => {
                    let raw = next_arg(&args, &mut i, "--quality")?;
                    quality = Quality::parse(&raw).ok_or_else(|| {
                        format!(
                            "Invalid quality: {raw}\nSupported: draft | film | insane\n\n{}",
                            usage()
                        )
                    })?;
                }
                "--help" | "-h" => return Err(usage().to_string()),
                flag => return Err(format!("Unknown flag: {flag}\n\n{}", usage())),
            }
            i += 1;
        }

        let (default_samples, default_bounces) = quality.defaults();
        let samples_per_pixel = samples_override.unwrap_or(default_samples).clamp(1, 4000);
        let max_bounces = bounces_override.unwrap_or(default_bounces).clamp(1, 128);
        let detected_threads = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let threads = threads_override.unwrap_or(detected_threads).clamp(1, 256);

        Ok(Self {
            width: width.clamp(64, 4096),
            height: height.clamp(64, 4096),
            scene,
            quality,
            samples_per_pixel,
            max_bounces,
            threads,
            seed,
            output,
        })
    }
}

fn parse_value<T: std::str::FromStr>(
    args: &[String],
    i: &mut usize,
    flag: &str,
) -> Result<T, String> {
    let Some(value) = args.get(*i + 1) else {
        return Err(format!("Missing value for {flag}\n\n{}", usage()));
    };
    *i += 1;
    value
        .parse::<T>()
        .map_err(|_| format!("Invalid value for {flag}: {value}\n\n{}", usage()))
}

fn next_arg(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    let Some(value) = args.get(*i + 1) else {
        return Err(format!("Missing value for {flag}\n\n{}", usage()));
    };
    *i += 1;
    Ok(value.clone())
}

fn usage() -> &'static str {
    "LumenForge: a cinematic CPU path tracer in pure Rust\n\
     Usage:\n\
       cargo run --release --bin lumenforge -- [--width N] [--height N] [--scene NAME] [--quality NAME] [--samples N] [--bounces N] [--threads N] [--seed N] [--output FILE]\n\
     Scenes:\n\
       gallery | orbit | monolith\n\
     Quality:\n\
       draft | film | insane\n\
     Example:\n\
       cargo run --release --bin lumenforge -- --scene monolith --quality film --width 1920 --height 1080 --threads 12 --output monolith.ppm"
}

#[derive(Clone)]
struct Rng64 {
    state: u64,
}

impl Rng64 {
    fn new(seed: u64) -> Self {
        let state = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Self { state }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn range_f64(&mut self, min: f64, max: f64) -> f64 {
        min + (max - min) * self.next_f64()
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Vec3 {
    x: f64,
    y: f64,
    z: f64,
}

impl Vec3 {
    fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    fn zero() -> Self {
        Self::new(0.0, 0.0, 0.0)
    }

    fn ones() -> Self {
        Self::new(1.0, 1.0, 1.0)
    }

    fn length(self) -> f64 {
        self.length_squared().sqrt()
    }

    fn length_squared(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }

    fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    fn cross(self, rhs: Self) -> Self {
        Self::new(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }

    fn unit(self) -> Self {
        self / self.length().max(1e-12)
    }

    fn near_zero(self) -> bool {
        let s = 1e-10;
        self.x.abs() < s && self.y.abs() < s && self.z.abs() < s
    }

    fn random_range(rng: &mut Rng64, min: f64, max: f64) -> Self {
        Self::new(
            rng.range_f64(min, max),
            rng.range_f64(min, max),
            rng.range_f64(min, max),
        )
    }

    fn random_in_unit_sphere(rng: &mut Rng64) -> Self {
        loop {
            let p = Self::random_range(rng, -1.0, 1.0);
            if p.length_squared() < 1.0 {
                return p;
            }
        }
    }

    fn random_unit_vector(rng: &mut Rng64) -> Self {
        loop {
            let v = Self::random_in_unit_sphere(rng);
            if v.length_squared() > 1e-14 {
                return v.unit();
            }
        }
    }

    fn random_in_unit_disk(rng: &mut Rng64) -> Self {
        loop {
            let p = Self::new(rng.range_f64(-1.0, 1.0), rng.range_f64(-1.0, 1.0), 0.0);
            if p.length_squared() < 1.0 {
                return p;
            }
        }
    }

    fn reflect(self, n: Self) -> Self {
        self - 2.0 * self.dot(n) * n
    }

    fn refract(self, n: Self, eta_ratio: f64) -> Self {
        let cos_theta = (-self).dot(n).min(1.0);
        let r_out_perp = eta_ratio * (self + cos_theta * n);
        let r_out_parallel = -((1.0 - r_out_perp.length_squared()).abs().sqrt()) * n;
        r_out_perp + r_out_parallel
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
        self.z += rhs.z;
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Mul for Vec3 {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self::Output {
        Self::new(self.x * rhs.x, self.y * rhs.y, self.z * rhs.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self::Output {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

impl Mul<Vec3> for f64 {
    type Output = Vec3;
    fn mul(self, rhs: Vec3) -> Self::Output {
        rhs * self
    }
}

impl Div<f64> for Vec3 {
    type Output = Self;
    fn div(self, rhs: f64) -> Self::Output {
        self * (1.0 / rhs)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self::Output {
        Self::new(-self.x, -self.y, -self.z)
    }
}

#[derive(Debug, Clone, Copy)]
struct Ray {
    origin: Vec3,
    dir: Vec3,
}

impl Ray {
    fn new(origin: Vec3, dir: Vec3) -> Self {
        Self { origin, dir }
    }

    fn at(self, t: f64) -> Vec3 {
        self.origin + t * self.dir
    }
}

#[derive(Debug, Clone, Copy)]
enum Material {
    Lambertian { albedo: Vec3 },
    Metal { albedo: Vec3, fuzz: f64 },
    Dielectric { ior: f64 },
    Emissive { color: Vec3 },
}

impl Material {
    fn emitted(self) -> Vec3 {
        match self {
            Self::Emissive { color } => color,
            _ => Vec3::zero(),
        }
    }

    fn scatter(self, ray_in: Ray, rec: &HitRecord, rng: &mut Rng64) -> Option<(Vec3, Ray)> {
        match self {
            Self::Lambertian { albedo } => {
                let mut scatter_direction = rec.normal + Vec3::random_unit_vector(rng);
                if scatter_direction.near_zero() {
                    scatter_direction = rec.normal;
                }
                let scattered = Ray::new(rec.p + rec.normal * 1e-4, scatter_direction);
                Some((albedo, scattered))
            }
            Self::Metal { albedo, fuzz } => {
                let reflected = ray_in.dir.unit().reflect(rec.normal);
                let scattered = Ray::new(
                    rec.p + rec.normal * 1e-4,
                    reflected + fuzz * Vec3::random_in_unit_sphere(rng),
                );
                if scattered.dir.dot(rec.normal) > 0.0 {
                    Some((albedo, scattered))
                } else {
                    None
                }
            }
            Self::Dielectric { ior } => {
                let refraction_ratio = if rec.front_face { 1.0 / ior } else { ior };
                let unit_direction = ray_in.dir.unit();

                let cos_theta = (-unit_direction).dot(rec.normal).min(1.0);
                let sin_theta = (1.0 - cos_theta * cos_theta).sqrt();

                let cannot_refract = refraction_ratio * sin_theta > 1.0;
                let direction = if cannot_refract
                    || reflectance(cos_theta, refraction_ratio) > rng.next_f64()
                {
                    unit_direction.reflect(rec.normal)
                } else {
                    unit_direction.refract(rec.normal, refraction_ratio)
                };

                let scattered = Ray::new(rec.p + direction * 1e-4, direction);
                Some((Vec3::ones(), scattered))
            }
            Self::Emissive { .. } => None,
        }
    }
}

fn reflectance(cosine: f64, ref_idx: f64) -> f64 {
    let r0 = ((1.0 - ref_idx) / (1.0 + ref_idx)).powi(2);
    r0 + (1.0 - r0) * (1.0 - cosine).powi(5)
}

#[derive(Debug, Clone, Copy)]
struct Sphere {
    center: Vec3,
    radius: f64,
    material: Material,
}

impl Sphere {
    fn new(center: Vec3, radius: f64, material: Material) -> Self {
        Self {
            center,
            radius,
            material,
        }
    }

    fn hit(&self, ray: Ray, t_min: f64, t_max: f64) -> Option<HitRecord> {
        let oc = ray.origin - self.center;
        let a = ray.dir.length_squared();
        let half_b = oc.dot(ray.dir);
        let c = oc.length_squared() - self.radius * self.radius;
        let discriminant = half_b * half_b - a * c;

        if discriminant < 0.0 {
            return None;
        }

        let sqrtd = discriminant.sqrt();
        let mut root = (-half_b - sqrtd) / a;
        if root < t_min || root > t_max {
            root = (-half_b + sqrtd) / a;
            if root < t_min || root > t_max {
                return None;
            }
        }

        let p = ray.at(root);
        let outward_normal = (p - self.center) / self.radius;

        Some(HitRecord::new(p, outward_normal, root, ray, self.material))
    }
}

#[derive(Debug, Clone, Copy)]
struct HitRecord {
    p: Vec3,
    normal: Vec3,
    t: f64,
    front_face: bool,
    material: Material,
}

impl HitRecord {
    fn new(p: Vec3, outward_normal: Vec3, t: f64, ray: Ray, material: Material) -> Self {
        let front_face = ray.dir.dot(outward_normal) < 0.0;
        let normal = if front_face {
            outward_normal
        } else {
            -outward_normal
        };

        Self {
            p,
            normal,
            t,
            front_face,
            material,
        }
    }
}

struct World {
    spheres: Vec<Sphere>,
    sky_bottom: Vec3,
    sky_top: Vec3,
    horizon_glow: Vec3,
}

impl World {
    fn hit(&self, ray: Ray, t_min: f64, t_max: f64) -> Option<HitRecord> {
        let mut closest = t_max;
        let mut best_hit: Option<HitRecord> = None;

        for sphere in &self.spheres {
            if let Some(hit) = sphere.hit(ray, t_min, closest) {
                closest = hit.t;
                best_hit = Some(hit);
            }
        }

        best_hit
    }

    fn background(&self, ray_dir: Vec3) -> Vec3 {
        let unit = ray_dir.unit();
        let t = 0.5 * (unit.y + 1.0);
        let base = (1.0 - t) * self.sky_bottom + t * self.sky_top;

        let sun_dir = Vec3::new(0.72, 0.58, 0.36).unit();
        let sun = unit.dot(sun_dir).max(0.0).powf(260.0);
        let horizon = (1.0 - (unit.y - 0.05).abs() * 3.6).max(0.0).powf(3.0);

        base + self.horizon_glow * (sun * 11.0 + horizon * 0.08)
    }
}

#[derive(Clone, Copy)]
struct Camera {
    origin: Vec3,
    lower_left_corner: Vec3,
    horizontal: Vec3,
    vertical: Vec3,
    u: Vec3,
    v: Vec3,
    lens_radius: f64,
}

impl Camera {
    fn new(
        lookfrom: Vec3,
        lookat: Vec3,
        vup: Vec3,
        vfov: f64,
        aspect_ratio: f64,
        aperture: f64,
        focus_dist: f64,
    ) -> Self {
        let theta = vfov.to_radians();
        let h = (theta / 2.0).tan();
        let viewport_height = 2.0 * h;
        let viewport_width = aspect_ratio * viewport_height;

        let w = (lookfrom - lookat).unit();
        let u = vup.cross(w).unit();
        let v = w.cross(u);

        let origin = lookfrom;
        let horizontal = focus_dist * viewport_width * u;
        let vertical = focus_dist * viewport_height * v;
        let lower_left_corner = origin - horizontal / 2.0 - vertical / 2.0 - focus_dist * w;

        Self {
            origin,
            lower_left_corner,
            horizontal,
            vertical,
            u,
            v,
            lens_radius: aperture / 2.0,
        }
    }

    fn get_ray(&self, s: f64, t: f64, rng: &mut Rng64) -> Ray {
        let rd = self.lens_radius * Vec3::random_in_unit_disk(rng);
        let offset = self.u * rd.x + self.v * rd.y;

        Ray::new(
            self.origin + offset,
            self.lower_left_corner + s * self.horizontal + t * self.vertical - self.origin - offset,
        )
    }
}

fn ray_color(ray: Ray, world: &World, depth: usize, rng: &mut Rng64) -> Vec3 {
    if depth == 0 {
        return Vec3::zero();
    }

    if let Some(rec) = world.hit(ray, 1e-4, f64::INFINITY) {
        let emitted = rec.material.emitted();
        if let Some((attenuation, scattered)) = rec.material.scatter(ray, &rec, rng) {
            emitted + attenuation * ray_color(scattered, world, depth - 1, rng)
        } else {
            emitted
        }
    } else {
        world.background(ray.dir)
    }
}

fn tonemap_and_gamma(color: Vec3, samples_per_pixel: usize) -> (u8, u8, u8) {
    let scale = 1.0 / samples_per_pixel.max(1) as f64;

    let mapped = Vec3::new(
        aces_tonemap(color.x * scale),
        aces_tonemap(color.y * scale),
        aces_tonemap(color.z * scale),
    );

    let corrected = Vec3::new(mapped.x.sqrt(), mapped.y.sqrt(), mapped.z.sqrt());

    (
        (255.999 * corrected.x.clamp(0.0, 0.999)) as u8,
        (255.999 * corrected.y.clamp(0.0, 0.999)) as u8,
        (255.999 * corrected.z.clamp(0.0, 0.999)) as u8,
    )
}

fn aces_tonemap(x: f64) -> f64 {
    let x = x.max(0.0);
    ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
}

fn build_scene(kind: SceneKind, aspect_ratio: f64, seed: u64) -> (World, Camera) {
    match kind {
        SceneKind::Gallery => build_gallery_scene(aspect_ratio, seed),
        SceneKind::Orbit => build_orbit_scene(aspect_ratio, seed),
        SceneKind::Monolith => build_monolith_scene(aspect_ratio, seed),
    }
}

fn build_gallery_scene(aspect_ratio: f64, seed: u64) -> (World, Camera) {
    let mut rng = Rng64::new(seed ^ 0xC0DE_FEED_1234_5678);
    let mut spheres = Vec::new();

    spheres.push(Sphere::new(
        Vec3::new(0.0, -1000.0, 0.0),
        1000.0,
        Material::Lambertian {
            albedo: Vec3::new(0.46, 0.43, 0.40),
        },
    ));

    for a in -11..11 {
        for b in -11..11 {
            let choose = rng.next_f64();
            let center = Vec3::new(
                a as f64 + 0.9 * rng.next_f64(),
                0.2,
                b as f64 + 0.9 * rng.next_f64(),
            );

            if (center - Vec3::new(4.0, 0.2, 0.0)).length() < 0.9 {
                continue;
            }

            let material = if choose < 0.68 {
                let albedo = Vec3::new(
                    rng.next_f64() * rng.next_f64(),
                    rng.next_f64() * rng.next_f64(),
                    rng.next_f64() * rng.next_f64(),
                );
                Material::Lambertian { albedo }
            } else if choose < 0.9 {
                let albedo = Vec3::new(
                    rng.range_f64(0.45, 1.0),
                    rng.range_f64(0.45, 1.0),
                    rng.range_f64(0.45, 1.0),
                );
                Material::Metal {
                    albedo,
                    fuzz: rng.range_f64(0.0, 0.4),
                }
            } else {
                Material::Dielectric { ior: 1.5 }
            };

            spheres.push(Sphere::new(center, 0.2, material));
        }
    }

    spheres.push(Sphere::new(
        Vec3::new(0.0, 1.0, 0.0),
        1.0,
        Material::Dielectric { ior: 1.5 },
    ));
    spheres.push(Sphere::new(
        Vec3::new(-4.0, 1.0, 0.0),
        1.0,
        Material::Lambertian {
            albedo: Vec3::new(0.30, 0.07, 0.08),
        },
    ));
    spheres.push(Sphere::new(
        Vec3::new(4.0, 1.0, 0.0),
        1.0,
        Material::Metal {
            albedo: Vec3::new(0.85, 0.82, 0.78),
            fuzz: 0.03,
        },
    ));

    spheres.push(Sphere::new(
        Vec3::new(0.0, 7.2, 0.0),
        1.4,
        Material::Emissive {
            color: Vec3::new(4.0, 3.7, 3.1),
        },
    ));

    let world = World {
        spheres,
        sky_bottom: Vec3::new(0.03, 0.05, 0.10),
        sky_top: Vec3::new(0.35, 0.52, 0.86),
        horizon_glow: Vec3::new(1.0, 0.58, 0.28),
    };

    let camera = Camera::new(
        Vec3::new(13.0, 2.5, 3.0),
        Vec3::new(0.0, 0.7, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        20.0,
        aspect_ratio,
        0.05,
        10.0,
    );

    (world, camera)
}

fn build_orbit_scene(aspect_ratio: f64, seed: u64) -> (World, Camera) {
    let mut rng = Rng64::new(seed ^ 0x1357_9BDF_2468_ACE0);
    let mut spheres = Vec::new();

    spheres.push(Sphere::new(
        Vec3::new(0.0, -1001.0, 0.0),
        1000.0,
        Material::Lambertian {
            albedo: Vec3::new(0.06, 0.07, 0.09),
        },
    ));

    spheres.push(Sphere::new(
        Vec3::new(0.0, 1.6, 0.0),
        1.45,
        Material::Dielectric { ior: 1.34 },
    ));

    for i in 0..28 {
        let angle = i as f64 / 28.0 * std::f64::consts::TAU;
        let r = 3.8 + (i as f64 * 0.33).sin() * 0.22;
        let center = Vec3::new(
            r * angle.cos(),
            1.35 + 0.15 * (angle * 2.5).sin(),
            r * angle.sin(),
        );
        let tint = 0.4 + 0.6 * rng.next_f64();
        spheres.push(Sphere::new(
            center,
            0.35,
            Material::Metal {
                albedo: Vec3::new(0.35 * tint, 0.55 * tint, 0.95 * tint),
                fuzz: 0.02,
            },
        ));
    }

    for i in 0..10 {
        let angle = i as f64 / 10.0 * std::f64::consts::TAU;
        let radius = 6.6;
        let center = Vec3::new(
            radius * angle.cos(),
            2.6 + 0.4 * (angle * 3.0).cos(),
            radius * angle.sin(),
        );
        let pulse = 0.8 + 0.4 * rng.next_f64();
        spheres.push(Sphere::new(
            center,
            0.45,
            Material::Emissive {
                color: Vec3::new(5.4 * pulse, 2.8 * pulse, 6.5 * pulse),
            },
        ));
    }

    let world = World {
        spheres,
        sky_bottom: Vec3::new(0.03, 0.01, 0.09),
        sky_top: Vec3::new(0.26, 0.10, 0.52),
        horizon_glow: Vec3::new(0.62, 0.21, 0.88),
    };

    let camera = Camera::new(
        Vec3::new(10.0, 4.2, 10.5),
        Vec3::new(0.0, 1.4, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        28.0,
        aspect_ratio,
        0.03,
        14.0,
    );

    (world, camera)
}

fn build_monolith_scene(aspect_ratio: f64, seed: u64) -> (World, Camera) {
    let mut rng = Rng64::new(seed ^ 0xDEAD_BEEF_55AA_1122);
    let mut spheres = Vec::new();

    spheres.push(Sphere::new(
        Vec3::new(0.0, -1002.0, 0.0),
        1000.0,
        Material::Lambertian {
            albedo: Vec3::new(0.06, 0.06, 0.06),
        },
    ));

    let tower_x = [-4.0, -1.2, 1.2, 4.0];
    for (idx, x) in tower_x.iter().enumerate() {
        let metallic = Material::Metal {
            albedo: Vec3::new(
                0.68 + idx as f64 * 0.04,
                0.70 + idx as f64 * 0.03,
                0.75 + idx as f64 * 0.03,
            ),
            fuzz: 0.01,
        };

        spheres.push(Sphere::new(Vec3::new(*x, 0.9, 0.0), 0.95, metallic));
        spheres.push(Sphere::new(Vec3::new(*x, 2.6, 0.0), 0.85, metallic));
        spheres.push(Sphere::new(Vec3::new(*x, 4.1, 0.0), 0.7, metallic));
    }

    spheres.push(Sphere::new(
        Vec3::new(0.0, 1.0, -3.1),
        1.1,
        Material::Dielectric { ior: 1.5 },
    ));
    spheres.push(Sphere::new(
        Vec3::new(0.0, 2.9, -2.1),
        0.85,
        Material::Dielectric { ior: 1.5 },
    ));

    for i in 0..18 {
        let angle = i as f64 / 18.0 * std::f64::consts::TAU;
        let r = 8.8;
        let c = Vec3::new(
            r * angle.cos(),
            6.7 + 0.35 * (angle * 4.0).sin(),
            r * angle.sin(),
        );
        let temp = rng.range_f64(0.8, 1.2);
        spheres.push(Sphere::new(
            c,
            0.72,
            Material::Emissive {
                color: Vec3::new(8.0 * temp, 6.8 * temp, 5.1 * temp),
            },
        ));
    }

    let world = World {
        spheres,
        sky_bottom: Vec3::new(0.02, 0.03, 0.04),
        sky_top: Vec3::new(0.15, 0.19, 0.24),
        horizon_glow: Vec3::new(0.98, 0.84, 0.68),
    };

    let camera = Camera::new(
        Vec3::new(9.6, 3.4, 16.0),
        Vec3::new(0.0, 2.4, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        24.0,
        aspect_ratio,
        0.01,
        18.0,
    );

    (world, camera)
}

fn render_scanline(
    y: usize,
    cfg: &Config,
    world: &World,
    camera: Camera,
    worker_id: usize,
) -> String {
    let mut rng = Rng64::new(hash_u64(
        cfg.seed ^ ((y as u64) << 17) ^ (worker_id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
    ));
    let mut row = String::with_capacity(cfg.width * 14);

    for x in 0..cfg.width {
        let mut pixel = Vec3::zero();
        for _ in 0..cfg.samples_per_pixel {
            let u = (x as f64 + rng.next_f64()) / (cfg.width - 1) as f64;
            let v = (y as f64 + rng.next_f64()) / (cfg.height - 1) as f64;
            let ray = camera.get_ray(u, v, &mut rng);
            pixel += ray_color(ray, world, cfg.max_bounces, &mut rng);
        }

        let (r, g, b) = tonemap_and_gamma(pixel, cfg.samples_per_pixel);
        let _ = writeln!(&mut row, "{} {} {}", r, g, b);
    }

    row
}

fn render(cfg: &Config) -> io::Result<()> {
    let aspect_ratio = cfg.width as f64 / cfg.height as f64;
    let (world, camera) = build_scene(cfg.scene, aspect_ratio, cfg.seed);
    let world = Arc::new(world);

    let file = File::create(&cfg.output)?;
    let mut out = BufWriter::new(file);

    writeln!(out, "P3")?;
    writeln!(out, "{} {}", cfg.width, cfg.height)?;
    writeln!(out, "255")?;

    let started = Instant::now();

    eprintln!(
        "LumenForge rendering scene={} quality={} size={}x{} spp={} bounces={} threads={} seed={}",
        cfg.scene.as_str(),
        cfg.quality.as_str(),
        cfg.width,
        cfg.height,
        cfg.samples_per_pixel,
        cfg.max_bounces,
        cfg.threads,
        cfg.seed
    );

    let (tx, rx) = mpsc::channel::<(usize, String)>();
    let mut handles = Vec::with_capacity(cfg.threads);

    for worker_id in 0..cfg.threads {
        let tx = tx.clone();
        let world = Arc::clone(&world);
        let cfg = cfg.clone();
        let camera = camera;

        handles.push(thread::spawn(move || {
            for y in (0..cfg.height).rev() {
                if y % cfg.threads != worker_id {
                    continue;
                }

                let row = render_scanline(y, &cfg, &world, camera, worker_id);
                if tx.send((y, row)).is_err() {
                    return;
                }
            }
        }));
    }
    drop(tx);

    let mut rows = vec![None; cfg.height];
    let mut received = 0usize;

    while let Ok((y, row)) = rx.recv() {
        rows[y] = Some(row);
        received += 1;

        if received % 8 == 0 || received == cfg.height {
            let progress = 100.0 * received as f64 / cfg.height as f64;
            let remaining = cfg.height.saturating_sub(received);
            eprintln!(
                "progress {:>5.1}% | scanlines remaining {}",
                progress, remaining
            );
        }

        if received == cfg.height {
            break;
        }
    }

    for handle in handles {
        if handle.join().is_err() {
            return Err(io::Error::other("render worker panicked"));
        }
    }

    for y in (0..cfg.height).rev() {
        let row = rows[y]
            .take()
            .ok_or_else(|| io::Error::other(format!("missing scanline {y}")))?;
        out.write_all(row.as_bytes())?;
    }

    out.flush()?;

    let elapsed = started.elapsed();
    eprintln!("done in {:.2?} -> {}", elapsed, cfg.output);
    Ok(())
}

fn seed_from_time() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    hash_u64(nanos ^ 0xD1CE_BA11_55AA_7788)
}

fn hash_u64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}

fn main() {
    if env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", usage());
        return;
    }

    let cfg = match Config::parse() {
        Ok(cfg) => cfg,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };

    if let Err(err) = render(&cfg) {
        eprintln!("render failed: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_defaults_make_sense() {
        let (draft_spp, draft_bounces) = Quality::Draft.defaults();
        let (film_spp, film_bounces) = Quality::Film.defaults();
        let (insane_spp, insane_bounces) = Quality::Insane.defaults();

        assert!(draft_spp < film_spp && film_spp < insane_spp);
        assert!(draft_bounces < film_bounces && film_bounces < insane_bounces);
    }

    #[test]
    fn tone_mapping_stays_in_range() {
        let dark = tonemap_and_gamma(Vec3::new(0.1, 0.1, 0.1), 1);
        let bright = tonemap_and_gamma(Vec3::new(30.0, 2.5, 0.8), 1);
        assert!(bright.0 > dark.0);
        assert!(bright.1 > dark.1);
        assert!(bright.2 > dark.2);
    }

    #[test]
    fn scene_parser_handles_known_values() {
        assert!(matches!(
            SceneKind::parse("gallery"),
            Some(SceneKind::Gallery)
        ));
        assert!(matches!(SceneKind::parse("orbit"), Some(SceneKind::Orbit)));
        assert!(matches!(
            SceneKind::parse("monolith"),
            Some(SceneKind::Monolith)
        ));
        assert!(SceneKind::parse("unknown").is_none());
    }
}
