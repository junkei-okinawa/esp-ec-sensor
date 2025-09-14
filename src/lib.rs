//! # ESP32 EC/TDS センサーライブラリ
//! 
//! ESP32でEC（電気伝導度）とTDS（総溶解固形分）を測定するためのRustライブラリです。
//! 電源制御機能付きで省電力動作をサポートし、外部Peripherals管理により複数センサーとの統合が可能です。
//! 
//! ## 簡単な使用例
//! 
//! ```no_run
//! use esp_ec_sensor::{EcSensor, SensorConfig};
//! use esp_idf_svc::hal::peripherals::Peripherals;
//! 
//! // センサーの初期化（ADC1を使用してWiFi競合を回避）
//! let peripherals = Peripherals::take().unwrap();
//! let config = SensorConfig::new().with_tds_factor(500.0);
//! let mut sensor = EcSensor::new(
//!     4,  // 電源制御用GPIO
//!     peripherals.pins.gpio1,  // ADC1対応ピン（WiFi競合回避）
//!     peripherals.adc1,
//!     Some(config)
//! ).expect("Sensor initialization failed");
//! 
//! // キャリブレーション
//! sensor.calibrate_zero(100).expect("Zero calibration failed");
//! sensor.calibrate_reference(3000, 1413.0).expect("Reference calibration failed");
//! 
//! // 測定実行
//! let reading = sensor.measure(Some(25.0)).expect("Measurement failed");
//! println!("EC: {:.1} μS/cm, TDS: {:.1} ppm", reading.ec_us_cm, reading.tds_ppm);
//! ```
//! 
//! ## WiFi競合に関する重要な注意
//! 
//! **ADC1対応のピンを使用してWiFi競合を回避してください**。ESP32ではWiFi使用時にADC2が利用できません。
//! 
//! ### ADC1対応ピン（ESP32S3）
//! - GPIO1, GPIO2, GPIO3, GPIO4, GPIO5, GPIO6, GPIO7, GPIO8, GPIO9, GPIO10
//! 
//! ### 推奨配線例
//! - GPIO1 (A1ピン): 最も一般的、XIAO ESP32S3で使いやすい
//! - GPIO2, GPIO3, GPIO4: その他の選択肢
//! 
//! ## キャリブレーション
//! 
//! ```no_run
//! # use esp_ec_sensor::{EcSensor, SensorConfig};
//! # use esp_idf_svc::hal::peripherals::Peripherals;
//! # let peripherals = Peripherals::take().unwrap();
//! # let mut sensor = EcSensor::new(4, peripherals.pins.gpio1, peripherals.adc1, None).unwrap();
//! 
//! // 1. ゼロ点キャリブレーション（蒸留水で）
//! sensor.calibrate_zero(150).expect("Zero calibration failed");
//! 
//! // 2. 標準溶液でのキャリブレーション（例：1.413mS/cm溶液）
//! sensor.calibrate_reference(2800, 1413.0).expect("Reference calibration failed");
//! 
//! assert!(sensor.get_calibration().is_calibrated);
//! ```
//! 
//! ## 詳細な実装例
//! 
//! より詳細な実装例（設定ファイルサポート、温度センサーとの統合など）については、
//! `examples/`ディレクトリを参照してください。

pub mod ec_sensor;

// メインのEC/TDSセンサー
pub use ec_sensor::{
    EcSensor, 
    EcReading, 
    CalibrationData, 
    SensorConfig
};
