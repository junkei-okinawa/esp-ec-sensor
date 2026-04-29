# ESP32 EC/TDS Sensor Library

ESP32でEC（電気伝導度）とTDS（総溶解固形分）を測定するためのRustライブラリです。
電源制御機能付きで省電力動作をサポートし、外部Peripherals管理により複数センサーとの統合が可能です。

## 特徴

- **ESP32S3対応**: XIAO ESP32S3開発ボードでテスト済み
- **WiFi競合回避**: ADC1（GPIO1）使用でWiFi機能との競合を回避
- **電源制御**: GPIO制御による省電力動作
- **外部Peripherals管理**: 複数センサーとのリソース共有
- **設定ファイルサポート**: `cfg.toml`による柔軟な設定管理
- **温度補正**: DS18B20温度センサーとの統合サポート

## クイックスタート

### 基本的な使用方法

```rust
use esp_ec_sensor::{EcSensor, SensorConfig};

// センサーの初期化
let config = SensorConfig::new().with_tds_factor(500.0);
let mut sensor = EcSensor::new(Some(config));

// キャリブレーション
sensor.calibrate_zero(100).expect("Zero calibration failed");
sensor.calibrate_reference(3000, 1413.0).expect("Reference calibration failed");

// 測定実行
let reading = sensor.measure_from_adc(2000, Some(25.0)).expect("Measurement failed");
println!("EC: {:.1} μS/cm, TDS: {:.1} ppm", reading.ec_us_cm, reading.tds_ppm);
```

### 配線例（XIAO ESP32S3）

```
TDS Sensor:
- VCC -> GPIO4 (Power control)
- GND -> GND  
- Signal -> GPIO1 (ADC1)

DS18B20 Temperature Sensor:
- VCC -> GPIO2 (Power control)
- GND -> GND
- Data -> GPIO3 (with 4.7kΩ pull-up)
```

## 詳細な実装例

より詳細な実装例（電源制御、外部Peripherals管理、設定ファイルサポートなど）については、
以下のexamplesディレクトリを参照してください：

- **[xiao_esp32s3_get_ec](examples/xiao_esp32s3_get_ec/)**: 基本的なEC/TDS測定
- **[xiao_esp32s3_get_ec_with_temp](examples/xiao_esp32s3_get_ec_with_temp/)**: EC/TDS + 温度測定の統合例
- **[xiao_esp32s3_low_level_api](examples/xiao_esp32s3_low_level_api/)**: 低レベルAPIを使用したEC/TDS測定

各exampleには以下が含まれます：
- 完全な配線図とコメント
- cfg.tomlによる設定管理
- 実測値に基づくキャリブレーション
- エラーハンドリングと安定化処理

## ビルドと実行

```bash
# 例：EC/TDS + 温度測定の統合例
cd examples/xiao_esp32s3_get_ec_with_temp

# 設定ファイルを編集
cp cfg.toml.example cfg.toml
# cfg.tomlでキャリブレーション値を調整

# ビルドと書き込み
cargo build
cargo run
```

## キャリブレーション

正確な測定には適切なキャリブレーションが必要です：

1. **ゼロ点**: 蒸留水または純水を使用
2. **基準点**: 既知のEC値を持つ標準溶液を使用

詳細なキャリブレーション手順は各exampleのREADMEを参照してください。

## ライセンス

MIT License