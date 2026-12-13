# 模块信息
模块名：engine (内部名：JiujianIME.Engine)。
用途：T9输入法输入引擎。

# 编译参考
目标：Windows 11。
架构及命名：AMD64: JiujianIME.Engine.AMD64.dll；ARM64: JiujianIME.Engine.ARM64.dll。
属性信息：PROPERTY->engine。

# 依赖
此模块在开发及运行时依赖JiujianIME.Base中的结构体和/或函数。JiujianIME.Base为动态链接库，运行时热加载热调用对应架构的库。
此模块在开发时如果增加了公共结构体和/或函数应当在JiujianIME.Base中增加，而非本模块，通过依赖进行调用。

# 功能设计
KeyMapping：按键映射，对按键和字母进行组合，包括：键0（分词），键1（ABC），键2（DEF），键3（GHI），键4（JKL），键5（MNO），键6（PQRS），键7（TUV），键8（WXYZ）。键盘布局可由用户自行调整，调整在JiujianIME.Config中进行。默认配置为：7->键0，8->键1，9->键2，4->键3，5->键4，6->键5，1->键6，2->键7，3->键8，-->选词上翻页，+->选词下翻页，enter->选中词上屏，÷->选词左移动，×->选词右移动，0双击->释放监听恢复数字输入，backspace->删除输入串最后一个字母。
InputStateMachine：输入状态机。维护数字串、数字串中的光标、已选拼音、已确认片段，支持回退、部分上屏、中途修改。
SyllableSegment：音节切分。把数字串切成合法的拼音序列。预编译"数字串 → 音节"的 Trie，输出切分图（DAG），不要穷举字母组合。
Thesaurus：词库，按数字串或拼音查字词，Double-Array Trie 或 FST，用 mmap 加载。
LanguageModel：语言模型，目前为汉语（拼音）。给词和词序列打分，起步用 unigram + bigram，做剪枝和量化。
Decoder：解码器，在词网格上找最优句子。Viterbi 或 Beam Search，支持增量解码。
CandidateManage：候选管理。合并整句、词组、单字，去重、排序、分页，惰性生成，翻页时再取。
PinyinFiltering：拼音筛选。提供拼音选项，选定后约束解码。
UserThesaurusAndLearning：用户词库与学习。记录选词频率、自动造词、时间衰减，并支持导入导出。数据库使用JiujianIME.Base中的Sqlite相关功能。
WordPredicts：联想预测。上屏后预测下一个词。
SimplifiedSpellingAndCompletion：简拼与补全。支持只输声母，或未输完时提前出候选。
ErrorCorrectionAndBlurredPronunciation：纠错与模糊音。处理邻键误触、漏按，以及 z/zh、n/l、in/ing 等。纠错路径要扣分，避免干扰正确输入。

# 特殊处理
引擎仅处理从NumPad输入的数字，如果NumLock未启用，则引擎不响应输入。如果用户输入字母，则转交微软拼音输入法或用户安装的其他拼音输入法处理。
