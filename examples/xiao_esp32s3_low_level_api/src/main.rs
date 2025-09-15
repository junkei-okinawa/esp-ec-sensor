//! XIAO ESP32S3で低レベルAPIを使用したEC/TDSセンサーの使用例
//! 
//! このサンプルは、アプリケーション側で柔軟な制御を行いたい場合の
//! 低レベルAPIの使用方法を示します。
//! 
//! ## 配線
//! - TDS Sensor VCC -> GPIO4 (電源制御)
//! - TDS Sensor GND -> GND  
//! - TDS Sensor Signal -> GPIO1 (ADC1対応、WiFi競合回避)
//!
//! ## 特徴
//! - アプリ側で電源制御、タイミング、サンプリングを完全制御
//! - 独自の温度補正アルゴリズムを実装可能
//! - 省電力アプリケーション向けの精密な電源管理

use esp_ec_sensor::{EcSensor, SensorConfig};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_sys as _; 
use log::*;
use std::thread;
use std::time::{Duration, Instant};

/// カスタム温度補正関数（例：非線形補正）
/// 
/// アプリケーション固有の補正アルゴリズムを実装できます。
fn custom_temperature_compensation(voltage_mv: f32, temperature_c: f32) -> f32 {
    // 非線形温度補正の例（実際のセンサー特性に合わせて調整）
    let temp_factor = 1.0 + 0.02 * (temperature_c - 25.0) + 0.0001 * (temperature_c - 25.0).powi(2);
    voltage_mv * temp_factor
}

/// カスタムEC計算関数（例：独自のキャリブレーションアルゴリズム）
fn custom_voltage_to_ec(voltage_mv: f32, temperature_c: f32) -> f32 {
    // 温度補正を適用
    let compensated_voltage = custom_temperature_compensation(voltage_mv, temperature_c);
    
    // 独自のキャリブレーション関数（例：3次多項式）
    let a = 0.0012;  // キャリブレーション係数
    let b = -0.5;    // オフセット
    let c = 0.0001;  // 非線形係数
    
    let ec_us_cm = a * compensated_voltage + b + c * compensated_voltage.powi(2);
    ec_us_cm.max(0.0) // 負の値を防ぐ
}

/// 省電力モードでの測定（短時間電源ON）
fn power_efficient_measurement(ec_sensor: &mut EcSensor, temperature_c: f32) -> anyhow::Result<(f32, f32, u16)> {
    info!("🔋 Power ON for measurement...");
    
    // 1. 電源をONにしてセンサーを安定化
    ec_sensor.power_on()?;
    
    // 2. センサー安定化待機（省電力アプリでは短く）
    FreeRtos::delay_ms(50);  // 最小限の安定化時間
    
    // 3. 精密測定（サンプル数を最小限に）
    let adc_value = ec_sensor.read_adc_averaged(3, 5)?;  // 3回サンプル、省電力
    
    // 4. すぐに電源をOFF
    ec_sensor.power_off()?;
    info!("⚡ Power OFF (efficient mode)");
    
    // 5. アプリ側で電圧変換とEC計算
    let voltage_mv = ec_sensor.adc_to_voltage(adc_value)?;
    let ec_us_cm = custom_voltage_to_ec(voltage_mv, temperature_c);
    let tds_ppm = ec_us_cm * 500.0 / 1000.0;  // TDS係数500
    
    Ok((ec_us_cm, tds_ppm, adc_value))
}

/// 高精度モードでの測定（長時間電源ON、多数サンプル）
fn high_precision_measurement(ec_sensor: &mut EcSensor, temperature_c: f32) -> anyhow::Result<(f32, f32, Vec<u16>)> {
    info!("🎯 High precision measurement mode...");
    
    // 1. 電源をONにしてセンサーを十分安定化
    ec_sensor.power_on()?;
    FreeRtos::delay_ms(200);  // 十分な安定化時間
    
    // 2. 多数サンプリングでノイズを減らす
    let mut samples = Vec::new();
    let sample_count = 20;
    
    for i in 0..sample_count {
        let adc_value = ec_sensor.read_adc_raw()?;
        samples.push(adc_value);
        
        if i % 5 == 0 {
            info!("  Sample {}/{}: ADC = {}", i + 1, sample_count, adc_value);
        }
        
        FreeRtos::delay_ms(25);  // サンプル間隔
    }
    
    // 3. 統計処理（外れ値除去、平均化）
    samples.sort();
    // 上下10%を除去して外れ値を削除
    let trim_count = sample_count / 10;
    let trimmed_samples = &samples[trim_count..sample_count - trim_count];
    let average_adc = trimmed_samples.iter().sum::<u16>() as f32 / trimmed_samples.len() as f32;
    
    // 4. 電源をOFF
    ec_sensor.power_off()?;
    info!("⚡ Power OFF (precision mode)");
    
    // 5. 精密なEC計算
    let voltage_mv = ec_sensor.adc_to_voltage(average_adc as u16)?;
    let ec_us_cm = custom_voltage_to_ec(voltage_mv, temperature_c);
    let tds_ppm = ec_us_cm * 500.0 / 1000.0;
    
    info!("📈 Statistics: {} samples, average ADC: {:.1}, voltage: {:.1}mV", 
          trimmed_samples.len(), average_adc, voltage_mv);
    
    Ok((ec_us_cm, tds_ppm, samples))
}

fn main() -> anyhow::Result<()> {
    // ESP-IDFの基本初期化
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    
    info!("=== XIAO ESP32S3 Low-Level API Example ===");
    info!("🔧 Application-controlled power, timing, and calculation");
    
    // 周辺機器を取得
    let peripherals = Peripherals::take().unwrap();
    
    // ECセンサーを初期化（シンプルな設定）
    let sensor_config = SensorConfig::new();
    
    let mut ec_sensor = EcSensor::new(
        4,  // power_pin: GPIO4
        peripherals.pins.gpio1,  // adc_pin: GPIO1 (ADC1)
        peripherals.adc1,
        Some(sensor_config)
    )?;
    
    info!("✓ EC sensor initialized for low-level control");
    
    let mut measurement_count = 0u32;
    let mut power_efficient_cycle = true;
    
    // メインループ：省電力モードと高精度モードを交互に実行
    loop {
        measurement_count += 1;
        let start_time = Instant::now();
        
        // 温度はアプリ側で管理（例：外部センサーから取得）
        let temperature_c = 24.5;  // 実際のアプリでは外部センサーから取得
        
        if power_efficient_cycle {
            // 省電力モード（通常測定）
            info!("🔋 --- Measurement #{} (Power Efficient Mode) ---", measurement_count);
            
            match power_efficient_measurement(&mut ec_sensor, temperature_c) {
                Ok((ec, tds, adc)) => {
                    let duration = start_time.elapsed();
                    info!("🟢 EC: {:.1} μS/cm, TDS: {:.1} ppm, ADC: {} (Time: {:?})", 
                          ec, tds, adc, duration);
                }
                Err(e) => {
                    error!("❌ Power efficient measurement failed: {:?}", e);
                }
            }
            
        } else {
            // 高精度モード（詳細測定）
            info!("🎯 --- Measurement #{} (High Precision Mode) ---", measurement_count);
            
            match high_precision_measurement(&mut ec_sensor, temperature_c) {
                Ok((ec, tds, samples)) => {
                    let duration = start_time.elapsed();
                    let min_adc = *samples.iter().min().unwrap();
                    let max_adc = *samples.iter().max().unwrap();
                    
                    info!("🔵 EC: {:.1} μS/cm, TDS: {:.1} ppm (Time: {:?})", ec, tds, duration);
                    info!("📉 ADC range: {} - {} (variation: {})", min_adc, max_adc, max_adc - min_adc);
                }
                Err(e) => {
                    error!("❌ High precision measurement failed: {:?}", e);
                }
            }
        }
        
        // モードを交互に切り替え（5回毎に高精度モード）
        if measurement_count % 5 == 0 {
            power_efficient_cycle = !power_efficient_cycle;
            let mode = if power_efficient_cycle { "🔋 Power Efficient" } else { "🎯 High Precision" };
            info!("🔄 Switching to {} mode", mode);
        }
        
        // アプリ側で制御された測定間隔
        thread::sleep(Duration::from_secs(3));
    }
}