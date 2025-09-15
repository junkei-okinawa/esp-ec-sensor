//! XIAO ESP32S3でEC/TDSセンサーを使用するサンプル
//! 
//! このサンプルは、Seeed Studio XIAO ESP32S3開発ボードを使用して、
//! TDSセンサーからEC値を読み取るプログラムです。
//! 
//! ## 配線
//! - TDS Sensor VCC -> GPIO4 (電源制御)
//! - TDS Sensor GND -> GND  
//! - TDS Sensor Signal -> GPIO1 (ADC1対応、WiFi競合回避)
//!
//! ## 注意
//! GPIO1はADC1に接続されており、WiFiとの競合を避けることができます。
//!
//! ## API使用方法の選択肢
//! 
//! ### 高レベルAPI（このexample）: 簡単な統合測定
//! ```rust
//! // 自動電源制御、ADC平均化、EC/TDS計算まで全自動
//! let reading = ec_sensor.measure(Some(25.0))?;
//! println!("EC: {:.1} μS/cm, TDS: {:.1} ppm", reading.ec_us_cm, reading.tds_ppm);
//! ```
//! 
//! ### 低レベルAPI: アプリ側での柔軟な制御
//! ```rust
//! // アプリ側で電源制御、タイミング、計算を完全制御
//! ec_sensor.power_on()?;
//! let adc_value = ec_sensor.read_adc_raw()?;           // 単発ADC読み取り
//! let avg_adc = ec_sensor.read_adc_averaged(10, 10)?;  // 複数回平均化
//! let voltage_mv = ec_sensor.adc_to_voltage(adc_value)?; // 電圧変換
//! ec_sensor.power_off()?;
//! 
//! // アプリ独自のEC計算ロジック
//! let custom_ec = custom_calculation(voltage_mv, temperature);
//! ```
//! 
//! 詳細な低レベルAPI使用例は `examples/xiao_esp32s3_low_level_api` を参照してください。

use esp_ec_sensor::{EcSensor, SensorConfig};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_sys as _; 
use log::*;
use std::thread;
use std::time::Duration;

fn main() -> anyhow::Result<()> {
    // ESP-IDFの基本初期化
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    
    info!("=== XIAO ESP32S3 EC/TDS Sensor Example ===");
    info!("TDS: GPIO4(power)/GPIO1(ADC1)");
    
    // 周辺機器を取得（アプリケーション側で一度だけ取得して共有）
    let peripherals = Peripherals::take().unwrap();
    
    // ECセンサーを新しいAPIで初期化
    let sensor_config = SensorConfig::new()
        .with_measurement_interval(Duration::from_secs(3))
        .with_tds_factor(500.0)
        .with_temp_coefficient(0.02);
    
    let mut ec_sensor = EcSensor::new(
        4,  // power_pin: GPIO4 (電源制御)
        peripherals.pins.gpio1,  // adc_pin: GPIO1 (ADC1対応、WiFi競合回避)
        peripherals.adc1,
        Some(sensor_config)
    )?;
    
    info!("✓ EC sensor initialized (TDS factor: {:.1}, Temp coeff: {:.3})", 
          ec_sensor.get_config().tds_factor, ec_sensor.get_config().temp_coefficient);
    
    // キャリブレーション実行（実測値に基づいて調整）
    ec_sensor.calibrate_zero(0)?;     // 乾燥時の実測値
    ec_sensor.calibrate_reference(1337, 7300.0)?;  // 塩水での実測値
    
    info!("✓ Calibration completed: {} ADC = {:.1} μS/cm", 
          1337, 7300.0);

    let mut measurement_count = 0u32;
    
    // 継続的な測定ループ
    loop {
        measurement_count += 1;
        info!("--- Measurement #{} ---", measurement_count);
        
        // 統合測定（自動電源制御、ADC平均化）
        match ec_sensor.measure(Some(25.0)) {
            Ok(reading) => {
                info!("📊 EC: {:.1} μS/cm, TDS: {:.1} ppm, ADC: {}", 
                    reading.ec_us_cm, reading.tds_ppm, reading.adc_value);
            }
            Err(e) => {
                error!("❌ EC measurement failed: {:?}", e);
            }
        }
        
        // 設定された間隔で待機
        thread::sleep(ec_sensor.get_config().measurement_interval);
        
        // 定期的にキャリブレーション情報を表示
        if measurement_count % 10 == 0 {
            let cal = ec_sensor.get_calibration();
            info!("");
            info!("📋 Calibration Status:");
            info!("   - Calibrated: {}", cal.is_calibrated);
            info!("   - Zero point ADC: {}", cal.zero_point_adc);
            info!("   - Reference ADC: {}", cal.reference_adc);
            info!("   - Reference EC: {:.1} μS/cm", cal.reference_ec);
            info!("");
        }
    }
}