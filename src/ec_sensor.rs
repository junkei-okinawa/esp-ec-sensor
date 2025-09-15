use esp_idf_sys::EspError;
use esp_idf_svc::hal::gpio::{AnyOutputPin, Output, PinDriver, ADCPin};
use esp_idf_svc::hal::adc::oneshot::{AdcChannelDriver, AdcDriver, config::AdcChannelConfig, config::Calibration};
use esp_idf_svc::hal::adc::{attenuation, ADC1};
use esp_idf_svc::hal::delay::FreeRtos;
use log::{info, warn, error};
use std::time::{Duration, Instant};

/// ESP32 EC/TDSセンサー制御構造体
/// 
/// 電源制御付きのEC/TDSセンサー
/// 
/// # WiFi競合に関する重要な注意
/// 
/// **WiFiとコンフリクトしないようにADC1のピンを渡すように注意してください**
/// 
/// ESP32では、WiFi使用時にADC2が使用できなくなります。そのため、ADC1のピンを使用することを強く推奨します。
/// 
/// ## ADC1対応ピン（ESP32S3）
/// - GPIO1, GPIO2, GPIO3, GPIO4, GPIO5, GPIO6, GPIO7, GPIO8, GPIO9, GPIO10
/// 
/// ## 推奨配線例
/// - GPIO1 (A1ピン): 最も一般的、XIAO ESP32S3で使いやすい
/// - GPIO2, GPIO3, GPIO4: その他の選択肢
pub struct EcSensor<T: ADCPin<Adc = ADC1> = esp_idf_svc::hal::gpio::Gpio1> {
    calibration: CalibrationData,
    config: SensorConfig,
    power_pin: Option<PinDriver<'static, AnyOutputPin, Output>>,
    // ADCコンポーネントをBoxで管理してライフタイム問題を解決
    adc_components: Option<Box<AdcComponents<T>>>,
}

// ADCコンポーネントを別構造体として定義（ジェネリック対応）
struct AdcComponents<T: ADCPin<Adc = ADC1>> {
    _adc_driver: (), // AdcDriverはAdcChannelDriverが所有
    adc_channel: AdcChannelDriver<'static, T, AdcDriver<'static, ADC1>>,
}

#[derive(Debug, Clone)]
pub struct CalibrationData {
    pub zero_point_adc: u16,
    pub reference_adc: u16,
    pub reference_ec: f32,
    pub is_calibrated: bool,
}

impl Default for CalibrationData {
    fn default() -> Self {
        Self {
            zero_point_adc: 0,
            reference_adc: 2048, // ADC中央値
            reference_ec: 1413.0, // 1.413 mS/cm標準溶液
            is_calibrated: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SensorConfig {
    pub measurement_interval: Duration,
    pub tds_factor: f32,
    pub temp_coefficient: f32,
    pub max_voltage_mv: u16,
    pub min_voltage_mv: u16,
}

impl Default for SensorConfig {
    fn default() -> Self {
        Self {
            measurement_interval: Duration::from_secs(1),
            tds_factor: 500.0,
            temp_coefficient: 0.02,
            max_voltage_mv: 3300,
            min_voltage_mv: 0,
        }
    }
}

impl SensorConfig {
    pub fn new() -> Self {
        Self::default()
    }
    
    pub fn with_measurement_interval(mut self, interval: Duration) -> Self {
        self.measurement_interval = interval;
        self
    }
    
    pub fn with_tds_factor(mut self, factor: f32) -> Self {
        self.tds_factor = factor;
        self
    }
    
    pub fn with_temp_coefficient(mut self, coefficient: f32) -> Self {
        self.temp_coefficient = coefficient;
        self
    }
    
    pub fn with_max_voltage_mv(mut self, voltage: u16) -> Self {
        self.max_voltage_mv = voltage;
        self
    }
    
    pub fn with_min_voltage_mv(mut self, voltage: u16) -> Self {
        self.min_voltage_mv = voltage;
        self
    }
}

#[derive(Debug)]
pub struct EcReading {
    pub ec_us_cm: f32,
    pub tds_ppm: f32,
    pub temperature: Option<f32>,
    pub measurement_time: Duration,
    pub is_calibrated: bool,
    pub adc_value: u16,
}

impl EcReading {
    /// 詳細な測定結果を文字列として返す
    pub fn detailed_format(&self) -> String {
        format!(
            "EC: {:.1} μS/cm, TDS: {:.1} ppm, ADC: {}, Temp: {}, Time: {:?}, Calibrated: {}",
            self.ec_us_cm,
            self.tds_ppm,
            self.adc_value,
            self.temperature.map_or("N/A".to_string(), |t| format!("{:.1}°C", t)),
            self.measurement_time,
            self.is_calibrated
        )
    }
}

impl<T: ADCPin<Adc = ADC1>> EcSensor<T> {
    /// 新しいセンサーインスタンスを作成（外部Peripherals管理、推奨API）
    /// 
    /// # Arguments
    /// * `power_pin_num` - 電源制御用GPIOピン番号
    /// * `adc_pin` - ADCデータピン（ADC1対応ピンを使用してWiFi競合を回避）
    /// * `adc1` - ADC1 peripheral
    /// * `config` - センサー設定（Noneの場合はデフォルト設定）
    /// 
    /// # WiFi競合回避のための重要な注意
    /// 
    /// **`adc_pin`にはADC1対応のピンを指定してください**。WiFi使用時にADC2は利用できません。
    /// 
    /// ## ADC1対応ピン（ESP32S3）
    /// - GPIO1, GPIO2, GPIO3, GPIO4, GPIO5, GPIO6, GPIO7, GPIO8, GPIO9, GPIO10
    /// 
    /// # Example
    /// ```no_run
    /// use esp_idf_svc::hal::peripherals::Peripherals;
    /// use esp_ec_sensor::{EcSensor, SensorConfig};
    /// 
    /// let peripherals = Peripherals::take().unwrap();
    /// let config = SensorConfig::new().with_tds_factor(500.0);
    /// 
    /// // GPIO1を使用（ADC1、WiFi競合なし）
    /// let mut ec_sensor = EcSensor::new(
    ///     4,  // power_pin: GPIO4
    ///     peripherals.pins.gpio1,  // ADC1対応ピン
    ///     peripherals.adc1,
    ///     Some(config)
    /// )?;
    /// 
    /// let reading = ec_sensor.measure(Some(25.0))?;
    /// ```
    pub fn new(
        power_pin_num: i32,
        adc_pin: T,
        adc1: ADC1,
        config: Option<SensorConfig>
    ) -> Result<Self, EspError> {
        let config = config.unwrap_or_default();
        
        // 電源制御ピンを初期化
        let mut power_pin = PinDriver::output(unsafe { AnyOutputPin::new(power_pin_num) })?;
        power_pin.set_low()?; // 初期状態は電源OFF
        
        // ADC1ドライバーを初期化
        let adc_driver = AdcDriver::new(adc1)?;
        
        // ADCチャンネルを設定
        let adc_channel = AdcChannelDriver::new(
            adc_driver,
            adc_pin,
            &AdcChannelConfig {
                attenuation: attenuation::DB_11,
                calibration: Calibration::default(),
                ..Default::default()
            }
        )?;
        
        let adc_components = AdcComponents {
            _adc_driver: (), // AdcDriverはAdcChannelDriverに移動
            adc_channel,
        };
        
        info!("EC sensor initialized with power control (GPIO{}) and ADC1 channel", power_pin_num);
        
        Ok(Self {
            calibration: CalibrationData::default(),
            config,
            power_pin: Some(power_pin),
            adc_components: Some(Box::new(adc_components)),
        })
    }

    /// センサーの電源をONにする（電源制御ピンが設定されている場合）
    pub fn power_on(&mut self) -> Result<(), EspError> {
        if let Some(ref mut pin) = self.power_pin {
            pin.set_high()?;
            FreeRtos::delay_ms(100); // センサー安定化時間
        }
        Ok(())
    }

    /// センサーの電源をOFFにする（電源制御ピンが設定されている場合）
    pub fn power_off(&mut self) -> Result<(), EspError> {
        if let Some(ref mut pin) = self.power_pin {
            pin.set_low()?;
        }
        Ok(())
    }

    /// 生ADC値を読み取る（低レベルAPI）
    /// 
    /// 電源制御は行わず、純粋にADCからの値を読み取ります。
    /// アプリ側で電源制御やタイミングを管理したい場合に使用してください。
    /// 
    /// # Returns
    /// ADC値（0-4095の範囲）
    /// 
    /// # Example
    /// ```no_run
    /// // アプリ側で電源制御とタイミングを管理
    /// ec_sensor.power_on()?;
    /// std::thread::sleep(std::time::Duration::from_millis(100));
    /// let adc_value = ec_sensor.read_adc_raw()?;
    /// ec_sensor.power_off()?;
    /// ```
    pub fn read_adc_raw(&mut self) -> Result<u16, EspError> {
        if let Some(ref mut adc_components) = self.adc_components {
            adc_components.adc_channel.read()
        } else {
            error!("ADC components not initialized. Use new() method with proper peripherals.");
            Err(EspError::from(esp_idf_sys::ESP_ERR_INVALID_STATE).unwrap())
        }
    }

    /// 複数回サンプリングして平均値を取得（低レベルAPI）
    /// 
    /// 指定した回数ADCを読み取り、平均値を返します。
    /// 電源制御は行わないため、アプリ側で事前に電源をONにしておいてください。
    /// 
    /// # Arguments
    /// * `sample_count` - サンプリング回数
    /// * `delay_ms` - サンプル間の待機時間（ミリ秒）
    /// 
    /// # Returns
    /// 平均ADC値（0-4095の範囲）
    /// 
    /// # Example
    /// ```no_run
    /// // アプリ側でノイズ対策のため10回平均を取得
    /// ec_sensor.power_on()?;
    /// let avg_adc = ec_sensor.read_adc_averaged(10, 10)?;
    /// let voltage = ec_sensor.adc_to_voltage(avg_adc)?;
    /// ec_sensor.power_off()?;
    /// ```
    pub fn read_adc_averaged(&mut self, sample_count: u8, delay_ms: u32) -> Result<u16, EspError> {
        if sample_count == 0 {
            return Err(EspError::from(esp_idf_sys::ESP_ERR_INVALID_ARG).unwrap());
        }

        let mut adc_sum = 0u32;
        
        for _ in 0..sample_count {
            let adc_value = self.read_adc_raw()?;
            adc_sum += adc_value as u32;
            
            if delay_ms > 0 {
                FreeRtos::delay_ms(delay_ms);
            }
        }
        
        Ok((adc_sum / sample_count as u32) as u16)
    }

    /// ADC値を電圧に変換（キャリブレーション込み）
    /// 
    /// 12ビットADCの値（0-4095）を電圧（mV）に変換します。
    /// 
    /// # Arguments
    /// * `adc_value` - ADCから読み取った値（0-4095）
    /// 
    /// # Returns
    /// 電圧値（mV単位）
    pub fn adc_to_voltage(&self, adc_value: u16) -> Result<f32, EspError> {
        // ESP32のADC特性を考慮した変換
        let voltage_mv = (adc_value as f32 * 3300.0) / 4095.0;
        
        // 電圧範囲チェック
        if voltage_mv < self.config.min_voltage_mv as f32 {
            warn!("Voltage too low: {:.1}mV", voltage_mv);
        } else if voltage_mv > self.config.max_voltage_mv as f32 {
            warn!("Voltage too high: {:.1}mV", voltage_mv);
        }
        
        Ok(voltage_mv)
    }

    /// 電圧からEC値への変換（温度補正込み）
    pub fn voltage_to_ec(&self, voltage_mv: f32, temperature: Option<f32>) -> Result<f32, EspError> {
        let temp_celsius = temperature.unwrap_or(25.0);
        
        // ゼロ点と基準点の電圧を計算
        let zero_voltage = self.adc_to_voltage(self.calibration.zero_point_adc)?;
        let ref_voltage = self.adc_to_voltage(self.calibration.reference_adc)?;
        
        let voltage_diff = voltage_mv - zero_voltage;
        let ref_voltage_diff = ref_voltage - zero_voltage;
        
        if ref_voltage_diff.abs() < 0.1 {
            error!("Invalid calibration data");
            return Err(EspError::from(esp_idf_sys::ESP_ERR_INVALID_ARG).unwrap());
        }
        
        let mut ec = (voltage_diff / ref_voltage_diff) * self.calibration.reference_ec;
        
        // 温度補正
        let temp_correction = 1.0 + self.config.temp_coefficient * (temp_celsius - 25.0);
        ec *= temp_correction;
        
        Ok(ec.max(0.0))
    }

    /// 統合測定メソッド（推奨API）
    /// 
    /// 内蔵ADCを使用してEC/TDS値を測定（自動電源制御付き）
    /// newメソッドで初期化されている必要があります。
    pub fn measure(&mut self, temperature: Option<f32>) -> Result<EcReading, EspError> {
        // 電源制御ピンが設定されている場合、電源をON
        self.power_on()?;
        
        // 複数回測定して平均化（ノイズ対策）
        let adc_average = self.read_adc_averaged(10, 10)?;
        
        // 測定実行
        let result = self.measure_from_adc(adc_average, temperature);
        
        // 電源制御ピンが設定されている場合、電源をOFF
        self.power_off()?;
        
        result
    }

    /// ADC値からEC/TDS値を測定（基本版）
    pub fn measure_from_adc(&mut self, adc_value: u16, temperature: Option<f32>) -> Result<EcReading, EspError> {
        let start_time = Instant::now();
        
        // 電圧に変換
        let voltage_mv = self.adc_to_voltage(adc_value)?;
        
        // EC値を計算
        let ec_us_cm = self.voltage_to_ec(voltage_mv, temperature)?;
        
        // TDS値を計算
        let tds_ppm = ec_us_cm * self.config.tds_factor / 1000.0;
        
        let measurement_time = start_time.elapsed();
        
        Ok(EcReading {
            ec_us_cm,
            tds_ppm,
            temperature,
            measurement_time,
            is_calibrated: self.calibration.is_calibrated,
            adc_value,
        })
    }

    /// ゼロ点キャリブレーション（蒸留水）
    pub fn calibrate_zero(&mut self, zero_adc: u16) -> Result<(), EspError> {
        self.calibration.zero_point_adc = zero_adc;
        info!("Zero point calibrated: ADC = {}", zero_adc);
        Ok(())
    }

    /// 標準溶液でのキャリブレーション
    pub fn calibrate_reference(&mut self, reference_adc: u16, reference_ec: f32) -> Result<(), EspError> {
        self.calibration.reference_adc = reference_adc;
        self.calibration.reference_ec = reference_ec;
        self.calibration.is_calibrated = true;
        
        info!("Reference calibrated: ADC = {}, EC = {:.1} μS/cm", reference_adc, reference_ec);
        Ok(())
    }
    
    /// キャリブレーション情報を取得
    /// 
    /// 現在のキャリブレーション設定を確認できます。
    /// キャリブレーションが完了しているかどうかは `is_calibrated` フィールドで確認できます。
    pub fn get_calibration(&self) -> &CalibrationData {
        &self.calibration
    }
    
    /// 設定情報を取得
    pub fn get_config(&self) -> &SensorConfig {
        &self.config
    }
}