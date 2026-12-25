/// Estadísticas de un conjunto de frametimes medidos (ms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStats {
    pub frames: usize,
    /// Fotogramas / tiempo total. No es la media de los FPS instantáneos.
    pub average_fps: f64,
    pub average_ms: f64,
    pub max_ms: f64,
    pub p99_ms: f64,
    /// 1000 / media del 1 % de fotogramas más lentos. Requiere 100 fotogramas.
    pub low_1_fps: Option<f64>,
    /// Igual con el 0,1 %. Requiere 1000 fotogramas.
    pub low_01_fps: Option<f64>,
}

/// Ordena `times` en el sitio. Ignora tiempos no positivos o no finitos.
pub fn frame_stats(times: &mut Vec<f64>) -> Option<FrameStats> {
    times.retain(|t| t.is_finite() && *t > 0.0);
    let n = times.len();
    if n == 0 {
        return None;
    }
    times.sort_unstable_by(|a, b| b.total_cmp(a)); // de más lento a más rápido
    let total: f64 = times.iter().sum();
    let low = |per_mille: usize, min_frames: usize| {
        (n >= min_frames).then(|| {
            let k = (n * per_mille).div_ceil(1000);
            1000.0 * k as f64 / times[..k].iter().sum::<f64>()
        })
    };
    Some(FrameStats {
        frames: n,
        average_fps: 1000.0 * n as f64 / total,
        average_ms: total / n as f64,
        max_ms: times[0],
        // Rango más cercano: el 99 % de los fotogramas tarda esto o menos.
        p99_ms: times[n - (n * 99).div_ceil(100)],
        low_1_fps: low(10, 100),
        low_01_fps: low(1, 1000),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_distribution() {
        // 990 fotogramas de 10 ms y 10 de 50 ms.
        let mut v = vec![10.0; 990];
        v.extend([50.0; 10]);
        let s = frame_stats(&mut v).unwrap();
        assert_eq!(s.frames, 1000);
        assert!((s.average_fps - 1000.0 * 1000.0 / 10_400.0).abs() < 1e-9);
        assert!((s.low_1_fps.unwrap() - 20.0).abs() < 1e-9);
        assert!((s.low_01_fps.unwrap() - 20.0).abs() < 1e-9);
        assert_eq!((s.p99_ms, s.max_ms), (10.0, 50.0));
    }

    #[test]
    fn average_fps_is_time_weighted() {
        // Media de FPS instantáneos: 505. Real: 2 fotogramas en 101 ms.
        let s = frame_stats(&mut vec![1.0, 100.0]).unwrap();
        assert!((s.average_fps - 2000.0 / 101.0).abs() < 1e-9);
    }

    #[test]
    fn lows_need_enough_frames() {
        let s = frame_stats(&mut vec![10.0; 99]).unwrap();
        assert_eq!((s.low_1_fps, s.low_01_fps), (None, None));
        let s = frame_stats(&mut vec![10.0; 999]).unwrap();
        assert!(s.low_1_fps.is_some() && s.low_01_fps.is_none());
    }

    #[test]
    fn invalid_times_are_ignored() {
        assert_eq!(frame_stats(&mut vec![0.0, -1.0, f64::NAN]), None);
        assert_eq!(frame_stats(&mut vec![0.0, 5.0]).unwrap().frames, 1);
    }
}
