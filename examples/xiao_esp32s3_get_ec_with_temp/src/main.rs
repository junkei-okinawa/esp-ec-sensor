//! XIAO ESP32S3でEC/TDSセンサーと温度センサーを使用するサンプル
//! 
//! このサンプルは、Seeed Studio XIAO ESP32S3開発ボードを使用して、
//! TDSセンサーからEC値を読み取り、DS18B20温度センサーから温度を取得します。
//! 
//! ## 配線
//! ### TDS Sensor (Power-controlled)
//! - TDS Sensor VCC -> GPIO4 (Power control pin)
//! - TDS Sensor GND -> GND  
//! - TDS Sensor Signal -> GPIO1 (ADC1対応、WiFi競合回避)
//!
//! ### DS18B20 Temperature Sensor (Power-controlled)
//! - DS18B20 VCC -> GPIO2 (Power control pin)
//! - DS18B20 GND -> GND
//! - DS18B20 DQ -> GPIO3 (Data pin)
//! - Pull-up resistor (4.7kΩ) between 3.3V and DQ pin
//!
//! ## 注意
//! - GPIO1はADC1に接続されており、WiFiとの競合を避けることができます。
//! - DS18B20温度センサーはRMTベースの1-Wireドライバーを使用します。
//! - 両方のセンサーがGPIO制御電源により省電力化されています。
//!
//! ## API使用方法の選択肢
//! 
//! ### 高レベルAPI（このexample）: 簡単な統合測定
//! ```rust
//! // 自動電源制御、温度補正込みEC/TDS計算
//! let temperature = temp_sensor.read_temperature()?;
//! let reading = ec_sensor.measure(Some(temperature))?;
//! ```
//! 
//! ### 低レベルAPI: アプリ側での柔軟な制御
//! ```rust
//! // 独自の温度補正アルゴリズムや省電力制御
//! ec_sensor.power_on()?;
//! let raw_adc = ec_sensor.read_adc_raw()?;
//! ec_sensor.power_off()?;
//! 
//! let voltage = ec_sensor.adc_to_voltage(raw_adc)?;
//! let custom_ec = my_temperature_compensation(voltage, temperature);
//! ```
//! 
//! 詳細な低レベルAPI使用例は `examples/xiao_esp32s3_low_level_api` を参照してください。

use esp_ec_sensor::{EcSensor, SensorConfig};
use simple_ds18b20_temp_sensor::TempSensor;
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_sys as _; 
use log::*;
use std::time::Duration;

/// アプリケーション設定
/// 
/// この構造体はビルド時に`config.toml`ファイルから
/// 読み込まれた設定を保持します。
#[toml_cfg::toml_config]
pub struct Config {
    // 温度センサー設定
    #[default(0.7)]
    temperature_offset_celsius: f32,
    
    // ECセンサーキャリブレーション設定
    #[default(0)]
    ec_zero_point_adc: u16,
    
    #[default(1337)]
    ec_reference_adc: u16,
    
    #[default(7300.0)]
    ec_reference_ec_us_cm: f32,
    
    #[default(500.0)]
    ec_tds_factor: f32,
    
    #[default(0.015)]
    ec_temp_coefficient: f32,
    
    // 測定設定
    #[default(5)]
    measurement_interval_seconds: u64,
    
    #[default(10)]
    measurement_adc_samples: u32,
}

fn main() -> anyhow::Result<()> {
    // ESP-IDFの基本初期化
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    
    // toml-cfgによって生成された設定定数を使用
    let config = CONFIG;
    
    info!("✓ Configuration loaded from cfg.toml");
    info!("Temperature offset: +{:.1}°C, TDS factor: {:.1}", 
          config.temperature_offset_celsius, config.ec_tds_factor);
    
    info!("=== XIAO ESP32S3 EC/TDS + Temperature Sensor Example ===");
    info!("DS18B20: GPIO2(power)/GPIO3(data), TDS: GPIO4(power)/GPIO1(ADC1)");
    
    // 周辺機器を取得（アプリケーション側で一度だけ取得して共有）
    let peripherals = Peripherals::take().unwrap();
    
    // 温度センサーを初期化（GPIO2: power, GPIO3: data, RMTチャンネル0）
    let mut temp_sensor = TempSensor::new(2, 3, peripherals.rmt.channel0)?;
    info!("✓ DS18B20 temperature sensor initialized");
    
    // ECセンサーを新しいAPIで初期化（cfg.tomlベース）
    let sensor_config = SensorConfig::new()
        .with_measurement_interval(Duration::from_secs(config.measurement_interval_seconds))
        .with_tds_factor(config.ec_tds_factor)
        .with_temp_coefficient(config.ec_temp_coefficient);
    
    let mut ec_sensor = EcSensor::new(
        4,  // power_pin: GPIO4 (電源制御)
        peripherals.pins.gpio1,  // adc_pin: GPIO1 (ADC1対応、WiFi競合回避)
        peripherals.adc1,
        Some(sensor_config)
    )?;
    
        info!("✓ EC sensor initialized (TDS factor: {:.1}, Temp coeff: {:.3})", 
          ec_sensor.get_config().tds_factor, ec_sensor.get_config().temp_coefficient);
    
    // キャリブレーション実行（cfg.tomlの値を使用）
    ec_sensor.calibrate_zero(config.ec_zero_point_adc)?;
    ec_sensor.calibrate_reference(config.ec_reference_adc, config.ec_reference_ec_us_cm)?;
    
    info!("✓ Calibration completed: {} ADC = {:.1} μS/cm", 
          config.ec_reference_adc, config.ec_reference_ec_us_cm);
    
    let mut measurement_count = 0u32;
    
    // 継続的な測定ループ
    loop {
        measurement_count += 1;
        info!("--- Measurement #{} ---", measurement_count);
        
        // 温度を測定（DS18B20補正版）
        let raw_temperature = match temp_sensor.read_temperature() {
            Ok(temp) => temp,
            Err(e) => {
                warn!("⚠️ Temperature sensor error: {:?}, using default 25.0°C", e);
                25.0
            }
        };
        
        // 温度オフセット補正（cfg.tomlベース）
        let corrected_temperature = raw_temperature + config.temperature_offset_celsius;
        info!("🌡️ Temperature: {:.1}°C", corrected_temperature);
        
        // ECセンサーで測定（温度補正あり）
        match ec_sensor.measure(Some(corrected_temperature)) {
            Ok(reading) => {
                info!("📊 EC: {:.1} μS/cm, TDS: {:.1} ppm (ADC: {})", 
                      reading.ec_us_cm, reading.tds_ppm, reading.adc_value);
            }
            Err(e) => {
                warn!("Failed to read EC/TDS: {:?}", e);
            }
        }
        
        std::thread::sleep(Duration::from_secs(config.measurement_interval_seconds));
    }
}
