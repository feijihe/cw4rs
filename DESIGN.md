> 因为我不熟悉 rust 的结构体，所有用 typescript 的类型来描述。

sensors.yaml
配置 `plugins` 和 `computed_devices`

其中 `plugins` 的类型是


```typescript
interface Attrs {
  read_method?: string // 读取方式，对应modbus不同的功能码，比如 保持寄存器 和 线圈
  write_method?: string
  formula?: string // 公式 ($AttrName / 100) + 20, 将传感器模拟量转换为实际单位对应数值
  write_formula?: string // 写入时间转换值，比例，($AttrName * 100), 写入 100，实际往寄存器写入10000
  batch_address?: number // 批量操作地址，多个传感器可以写入，这个地址会映射写入所有传感器地址
  unit?: string // 单位
  unitType?: string // 保留 单位类型，用于实现单位自动转换
  min?: number // 通过公式计算之后，如果配置了min, 将结果与 min 取最大值
  max?: number // 通过公式计算之后，如果配置了max, 将结果与 max 取最小值
}

interface SensorConfig extends Attrs {
  address: number // modbus 读取地址
  writeAddress?: number // modbus 写入地址 （读写分离）
}

type SensorName = string
type AttrName = string

interface Plugin {
  name: string // 插件名称
  type: string // 传感器类型
  index: number // xv
  attributes: Record<AttrName, Attrs>
  sensors: Record<SensorName, Record<AttrName, SensorConfig>>
}


type Plugins = Plugin[]
```

`computed_devices` 的类型
```typescript
interface ComputedSensor {
    address: number // modbus 的地址，用于把计算结果写入后供 HMI 等设备读取
    decimal_places?: number // 保留的小数位数 默认 0
    expression: string // 计算过程， 比如 Temperatures.T4.value - Temperatures.T1.value， 表示将 plugin name 是 Temperatures 中是为 SensorName 是 T4 属性 value 的值 减去 plugin name 是 Temperatures 中是 SensorName 是 T1 属性 value 的值
    label?: string // 描述
    name: string // 比如 T4-T1， 可以通过 name 得到这个 computed_sensor
    type?: string
    unit?: string
}

type ComputedSensors = ComputedSensor[]
```
